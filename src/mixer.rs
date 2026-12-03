use std::f32::consts::TAU;

pub const LAYERS: usize = 2;
const VOICES: usize = 32;

#[derive(Debug, Clone, Copy)]
pub struct Pulse {
    pub at_ms: f32,
    pub ms: f32,
    pub freq: f32,
    pub freq_end: f32,
    pub gain: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub pan: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum Command {
    Pulse(Pulse),
    Layer {
        index: usize,
        freq: f32,
        gain: f32,
        attack_ms: f32,
        release_ms: f32,
    },
    Master(f32),
    Silence,
}

#[derive(Clone, Copy)]
struct Voice {
    delay: u32,
    position: u32,
    length: u32,
    attack: f32,
    release: f32,
    phase: f32,
    step_start: f32,
    step_end: f32,
    gain_left: f32,
    gain_right: f32,
}

#[derive(Clone, Copy, Default)]
struct Layer {
    phase: f32,
    step: f32,
    current: f32,
    target: f32,
    rise: f32,
    fall: f32,
}

pub struct Mixer {
    rate: f32,
    voices: [Option<Voice>; VOICES],
    layers: [Layer; LAYERS],
    master: f32,
}

impl Mixer {
    pub fn new(rate: f32) -> Self {
        Self {
            rate,
            voices: [None; VOICES],
            layers: [Layer::default(); LAYERS],
            master: 1.0,
        }
    }

    fn samples(&self, ms: f32) -> f32 {
        (ms.max(0.0) * self.rate / 1000.0).max(1.0)
    }

    fn smoothing(&self, ms: f32) -> f32 {
        1.0 - (-3.0 / self.samples(ms)).exp()
    }

    fn free_slot(&mut self) -> &mut Option<Voice> {
        let index = self
            .voices
            .iter()
            .position(Option::is_none)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, slot)| {
                        slot.map(|voice| voice.delay + voice.length - voice.position)
                            .unwrap_or(0)
                    })
                    .map(|(index, _)| index)
                    .unwrap_or(0)
            });
        &mut self.voices[index]
    }

    pub fn apply(&mut self, command: Command) {
        match command {
            Command::Pulse(pulse) => {
                let pan = pulse.pan.clamp(-1.0, 1.0);
                let gain = pulse.gain.max(0.0);
                let voice = Voice {
                    delay: (pulse.at_ms.max(0.0) * self.rate / 1000.0) as u32,
                    position: 0,
                    length: self.samples(pulse.ms) as u32,
                    attack: self.samples(pulse.attack_ms),
                    release: self.samples(pulse.release_ms),
                    phase: 0.0,
                    step_start: TAU * pulse.freq.max(1.0) / self.rate,
                    step_end: TAU * pulse.freq_end.max(1.0) / self.rate,
                    gain_left: gain * (1.0 - pan).min(1.0),
                    gain_right: gain * (1.0 + pan).min(1.0),
                };
                *self.free_slot() = Some(voice);
            }
            Command::Layer {
                index,
                freq,
                gain,
                attack_ms,
                release_ms,
            } => {
                let step = TAU * freq.max(1.0) / self.rate;
                let rise = self.smoothing(attack_ms);
                let fall = self.smoothing(release_ms);
                if let Some(layer) = self.layers.get_mut(index) {
                    layer.step = step;
                    layer.target = gain.max(0.0);
                    layer.rise = rise;
                    layer.fall = fall;
                }
            }
            Command::Master(gain) => self.master = gain.max(0.0),
            Command::Silence => {
                self.voices = [None; VOICES];
                for layer in &mut self.layers {
                    layer.target = 0.0;
                }
            }
        }
    }

    pub fn next_frame(&mut self) -> (f32, f32) {
        let mut left = 0.0f32;
        let mut right = 0.0f32;

        for slot in self.voices.iter_mut() {
            let Some(voice) = slot else { continue };
            if voice.delay > 0 {
                voice.delay -= 1;
                continue;
            }
            let elapsed = voice.position as f32;
            let remaining = (voice.length - voice.position) as f32;
            let envelope = (elapsed / voice.attack)
                .min(remaining / voice.release)
                .min(1.0);
            let progress = elapsed / voice.length as f32;
            voice.phase += voice.step_start + (voice.step_end - voice.step_start) * progress;
            if voice.phase > TAU {
                voice.phase -= TAU;
            }
            let sample = voice.phase.sin() * envelope;
            left += sample * voice.gain_left;
            right += sample * voice.gain_right;
            voice.position += 1;
            if voice.position >= voice.length {
                *slot = None;
            }
        }

        for layer in &mut self.layers {
            let coefficient = if layer.target > layer.current {
                layer.rise
            } else {
                layer.fall
            };
            layer.current += (layer.target - layer.current) * coefficient;
            if layer.current < 1.0e-4 && layer.target == 0.0 {
                layer.current = 0.0;
                continue;
            }
            layer.phase += layer.step;
            if layer.phase > TAU {
                layer.phase -= TAU;
            }
            let sample = layer.phase.sin() * layer.current;
            left += sample;
            right += sample;
        }

        ((left * self.master).tanh(), (right * self.master).tanh())
    }
}
