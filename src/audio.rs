use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use cpal::{
    Device, DeviceId, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream,
    StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::mixer::{Command, Mixer};

pub struct Output {
    pub description: String,
    id: Option<DeviceId>,
    commands: Producer<Command>,
    failed: Arc<AtomicBool>,
    _stream: Stream,
}

impl Output {
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn is_default(&self) -> bool {
        let default = cpal::default_host()
            .default_output_device()
            .and_then(|device| device.id().ok());
        self.id.is_some() && self.id == default
    }

    pub fn send(&mut self, command: Command) {
        let _ = self.commands.push(command);
    }
}

fn describe(device: &Device) -> String {
    device
        .description()
        .map(|description| description.to_string())
        .unwrap_or_default()
}

const KNOWN_NAME: &str = "wireless controller";

fn rank(description: &str, needle: &str) -> Option<usize> {
    let description = description.to_lowercase();
    if !needle.is_empty() && description.contains(needle) {
        Some(0)
    } else if description.contains(KNOWN_NAME) {
        Some(1)
    } else {
        None
    }
}

pub fn open(needle: &str) -> Result<Output, Box<dyn Error>> {
    let needle = needle.trim().to_lowercase();
    let host = cpal::default_host();
    let mut found: Option<(usize, Device, String)> = None;
    for device in host.output_devices()? {
        let description = describe(&device);
        let channels = device
            .default_output_config()
            .map(|config| config.channels())
            .unwrap_or(0);
        if channels < 4 {
            continue;
        }
        let Some(rank) = rank(&description, &needle) else {
            continue;
        };
        if found.as_ref().is_none_or(|(best, _, _)| rank < *best) {
            found = Some((rank, device, description));
        }
    }
    let (_, device, description) =
        found.ok_or("no DualSense output device with 4+ channels found")?;

    let supported = device.default_output_config()?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let (commands, consumer) = RingBuffer::new(256);
    let failed = Arc::new(AtomicBool::new(false));

    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, consumer, failed.clone())?,
        SampleFormat::I16 => build::<i16>(&device, config, consumer, failed.clone())?,
        SampleFormat::I32 => build::<i32>(&device, config, consumer, failed.clone())?,
        other => return Err(format!("unsupported sample format {other}").into()),
    };
    stream.play()?;

    Ok(Output {
        description,
        id: device.id().ok(),
        commands,
        failed,
        _stream: stream,
    })
}

fn build<T>(
    device: &Device,
    config: StreamConfig,
    mut consumer: Consumer<Command>,
    failed: Arc<AtomicBool>,
) -> Result<Stream, Box<dyn Error>>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut mixer = Mixer::new(config.sample_rate as f32);

    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &OutputCallbackInfo| {
            while let Ok(command) = consumer.pop() {
                mixer.apply(command);
            }
            for frame in data.chunks_mut(channels) {
                let (left, right) = mixer.next_frame();
                for (index, sample) in frame.iter_mut().enumerate() {
                    *sample = T::from_sample(match index {
                        2 => left,
                        3 => right,
                        _ => 0.0,
                    });
                }
            }
        },
        move |err| match err.kind() {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            _ => {
                eprintln!("audio error: {err}");
                failed.store(true, Ordering::Relaxed);
            }
        },
        None,
    )?;
    Ok(stream)
}
