use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use hidapi::{BusType, DeviceInfo, HidApi, HidDevice};

use crate::dualsense::{
    OutputState, PRODUCT_IDS, PadState, TriggerEffect, USB_INPUT_REPORT_SIZE, VENDOR_ID,
    parse_usb_input, trigger_off, usb_report,
};

const PRESS_THRESHOLD: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Right,
    Left,
    Both,
    Auto,
}

impl Side {
    pub fn parse(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "r2" => Self::Right,
            "l2" => Self::Left,
            "both" => Self::Both,
            _ => Self::Auto,
        }
    }

    fn targets(self, pad: PadState) -> (bool, bool) {
        match self {
            Self::Right => (true, false),
            Self::Left => (false, true),
            Self::Both => (true, true),
            Self::Auto => {
                let left = pad.l2 > PRESS_THRESHOLD && pad.l2 > pad.r2;
                (!left, left)
            }
        }
    }
}

pub enum HidCommand {
    Enable(bool),
    Base(Option<[u8; 3]>),
    Light {
        color: [u8; 3],
        ms: u64,
        blink_ms: u64,
    },
    Trigger {
        side: Side,
        effect: TriggerEffect,
        ms: u64,
    },
    Hold(Option<(Side, TriggerEffect)>),
    Watch(Option<(usize, u8)>),
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadEvent {
    Pressed,
    Link(bool),
    Wireless(bool),
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Sent {
    right: Option<TriggerEffect>,
    left: Option<TriggerEffect>,
    light: Option<[u8; 3]>,
}

struct Light {
    color: [u8; 3],
    started: Instant,
    until: Instant,
    blink_ms: u64,
}

struct Worker {
    events: Box<dyn Fn(PadEvent)>,
    enabled: bool,
    api: Option<HidApi>,
    device: Option<HidDevice>,
    attempt: Option<Instant>,
    error: Option<String>,
    wireless: bool,
    pad: PadState,
    watch: Option<(usize, u8)>,
    base: Option<[u8; 3]>,
    light: Option<Light>,
    pulse: Option<(Side, TriggerEffect, Instant)>,
    hold: Option<(Side, TriggerEffect)>,
    sent: Sent,
}

fn is_gamepad(info: &DeviceInfo) -> bool {
    info.vendor_id() == VENDOR_ID
        && PRODUCT_IDS.contains(&info.product_id())
        && info.usage_page() == 0x01
        && info.usage() == 0x05
}

impl Worker {
    fn open(&mut self) -> Result<HidDevice, (String, bool)> {
        if self.api.is_none() {
            self.api = Some(HidApi::new().map_err(|err| (err.to_string(), false))?);
        }
        let Some(api) = self.api.as_mut() else {
            return Err(("hid api unavailable".to_string(), false));
        };
        api.refresh_devices()
            .map_err(|err| (err.to_string(), false))?;
        let wired = api
            .device_list()
            .find(|info| is_gamepad(info) && matches!(info.bus_type(), BusType::Usb));
        let Some(info) = wired else {
            let wireless = api
                .device_list()
                .any(|info| is_gamepad(info) && matches!(info.bus_type(), BusType::Bluetooth));
            let text = if wireless {
                "DualSense is on Bluetooth: connect it by USB cable or through DSX"
            } else {
                "no USB DualSense gamepad interface found"
            };
            return Err((text.to_string(), wireless));
        };
        info.open_device(api)
            .map_err(|err| (err.to_string(), false))
    }

    fn set_wireless(&mut self, wireless: bool) {
        if self.wireless != wireless {
            self.wireless = wireless;
            (self.events)(PadEvent::Wireless(wireless));
        }
    }

    fn connect(&mut self) {
        if !self.enabled || self.device.is_some() {
            return;
        }
        if self
            .attempt
            .is_some_and(|attempt| attempt.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.attempt = Some(Instant::now());
        match self.open() {
            Ok(device) => {
                println!("hid: connected");
                (self.events)(PadEvent::Link(true));
                self.device = Some(device);
                self.error = None;
                self.sent = Sent::default();
                self.set_wireless(false);
            }
            Err((text, wireless)) => {
                if self.error.as_deref() != Some(text.as_str()) {
                    println!("hid: {text}");
                    self.error = Some(text);
                }
                self.set_wireless(wireless);
            }
        }
    }

    fn drop_device(&mut self, reason: &str) {
        println!("hid: {reason}");
        if self.device.is_some() {
            (self.events)(PadEvent::Link(false));
        }
        self.device = None;
        self.sent = Sent::default();
        self.pad = PadState::default();
    }

    fn desired(&mut self, now: Instant) -> (TriggerEffect, TriggerEffect, Option<[u8; 3]>) {
        if self.light.as_ref().is_some_and(|light| now >= light.until) {
            self.light = None;
        }
        if self.pulse.is_some_and(|(_, _, until)| now >= until) {
            self.pulse = None;
        }
        let light = match &self.light {
            Some(light) => {
                let elapsed = now.duration_since(light.started).as_millis() as u64;
                let lit = light.blink_ms == 0 || (elapsed / light.blink_ms) % 2 == 0;
                Some(if lit { light.color } else { [0, 0, 0] })
            }
            None => self.base,
        };

        let mut right = None;
        let mut left = None;
        let layers = [
            self.hold,
            self.pulse.map(|(side, effect, _)| (side, effect)),
        ];
        for (side, effect) in layers.into_iter().flatten() {
            let (to_right, to_left) = side.targets(self.pad);
            if to_right {
                right = Some(effect);
            }
            if to_left {
                left = Some(effect);
            }
        }
        (
            right.unwrap_or_else(trigger_off),
            left.unwrap_or_else(trigger_off),
            light,
        )
    }

    fn flush(&mut self) {
        let (right, left, light) = self.desired(Instant::now());
        let Some(device) = &self.device else {
            return;
        };
        let mut state = OutputState::default();
        if self.sent.right != Some(right) {
            state.right_trigger = Some(right);
        }
        if self.sent.left != Some(left) {
            state.left_trigger = Some(left);
        }
        if light.is_some() && self.sent.light != light {
            state.lightbar = light;
        }
        if state.right_trigger.is_none() && state.left_trigger.is_none() && state.lightbar.is_none()
        {
            return;
        }
        match device.write(&usb_report(&state)) {
            Ok(_) => {
                self.sent = Sent {
                    right: Some(right),
                    left: Some(left),
                    light: light.or(self.sent.light),
                };
            }
            Err(err) => self.drop_device(&format!("write failed: {err}")),
        }
    }

    fn poll_input(&mut self) {
        let Some(device) = &self.device else {
            return;
        };
        let mut buffer = [0u8; USB_INPUT_REPORT_SIZE];
        match device.read_timeout(&mut buffer, 8) {
            Ok(size) => {
                let Some(pad) = parse_usb_input(&buffer[..size]) else {
                    return;
                };
                if let Some(button) = self.watch {
                    if pad.pressed(button) && !self.pad.pressed(button) {
                        (self.events)(PadEvent::Pressed);
                    }
                }
                self.pad = pad;
            }
            Err(err) => self.drop_device(&format!("read failed: {err}")),
        }
    }

    fn release(&mut self) {
        self.pulse = None;
        self.hold = None;
        self.light = None;
        self.flush();
    }

    fn apply(&mut self, command: HidCommand) -> bool {
        match command {
            HidCommand::Enable(enabled) => {
                if self.enabled && !enabled {
                    self.release();
                    if self.device.is_some() {
                        self.drop_device("released");
                    }
                }
                if enabled && !self.enabled {
                    self.attempt = None;
                    self.error = None;
                }
                if !enabled {
                    self.set_wireless(false);
                }
                self.enabled = enabled;
            }
            HidCommand::Base(color) => self.base = color,
            HidCommand::Light {
                color,
                ms,
                blink_ms,
            } => {
                let now = Instant::now();
                self.light = Some(Light {
                    color,
                    started: now,
                    until: now + Duration::from_millis(ms),
                    blink_ms,
                });
            }
            HidCommand::Trigger { side, effect, ms } => {
                self.pulse = Some((side, effect, Instant::now() + Duration::from_millis(ms)));
            }
            HidCommand::Hold(hold) => self.hold = hold,
            HidCommand::Watch(button) => self.watch = button,
            HidCommand::Quit => return false,
        }
        true
    }

    fn run(mut self, commands: Receiver<HidCommand>) {
        'outer: loop {
            self.connect();
            if self.device.is_some() {
                loop {
                    match commands.try_recv() {
                        Ok(command) => {
                            if !self.apply(command) {
                                break 'outer;
                            }
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => break 'outer,
                    }
                }
                self.flush();
                self.poll_input();
            } else {
                match commands.recv_timeout(Duration::from_millis(500)) {
                    Ok(command) => {
                        if !self.apply(command) {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        self.release();
    }
}

pub fn spawn(
    events: impl Fn(PadEvent) + Send + 'static,
) -> (Sender<HidCommand>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        let worker = Worker {
            events: Box::new(events),
            enabled: false,
            api: None,
            device: None,
            attempt: None,
            error: None,
            wireless: false,
            pad: PadState::default(),
            watch: None,
            base: None,
            light: None,
            pulse: None,
            hold: None,
            sent: Sent::default(),
        };
        worker.run(rx);
    });
    (tx, handle)
}
