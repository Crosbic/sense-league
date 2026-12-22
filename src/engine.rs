use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use tungstenite::{Message, connect};

use crate::{
    audio::{self, Output},
    config::{Config, Effect, LightColor, TriggerPulse},
    dualsense::{TriggerEffect, button, led_color, trigger_feedback, trigger_vibration},
    hid::{self, HidCommand, PadEvent, Side},
    mixer::{Command, Pulse},
    presets, protocol,
    tracker::{TeamColors, Tracker, Trigger},
};

pub const HELP: &str = "test commands: hit [0..1] | other | crossbar | save | land | jump | airjump | demo | demoed | goal | mygoal | against | countdown | start | win | loss | boost [on|off] | super [on|off] | team blue|orange|off | silence | quit";
const BLUE: [u8; 3] = [0x18, 0x73, 0xFF];
const ORANGE: [u8; 3] = [0xC2, 0x64, 0x18];
const LOG_LINES: usize = 60;
const WAKE: Duration = Duration::from_secs(6);

pub enum Input {
    Message(String, Option<u64>),
    Link(bool),
    Pad(PadEvent),
    Test(String),
    Reload,
    Wake,
    Rest,
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    pub at: u64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub link: bool,
    pub active: bool,
    pub audio: Option<String>,
    pub audio_error: Option<String>,
    pub audio_default: bool,
    pub hid: bool,
    pub wireless: bool,
    pub player: Option<String>,
    pub team: Option<[u8; 3]>,
    pub config_error: Option<String>,
    pub log: VecDeque<LogLine>,
}

pub type SharedStatus = Arc<Mutex<Status>>;

pub struct Options {
    pub config_path: PathBuf,
    pub dry: bool,
    pub always_on: bool,
    pub linger: bool,
}

pub struct Summary {
    pub counts: BTreeMap<&'static str, u32>,
    pub parse_errors: u32,
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

pub fn spawn_stats(url: String, tx: Sender<Input>) {
    thread::spawn(move || {
        let mut waiting_reported = false;
        loop {
            let mut socket = match connect(url.as_str()) {
                Ok((socket, _)) => socket,
                Err(err) => {
                    if !waiting_reported {
                        println!("stats: waiting for {url} ({err})");
                        waiting_reported = true;
                    }
                    thread::sleep(Duration::from_secs(1));
                    continue;
                }
            };
            waiting_reported = false;
            if tx.send(Input::Link(true)).is_err() {
                return;
            }
            loop {
                let text = match socket.read() {
                    Ok(Message::Text(text)) => text.as_str().to_owned(),
                    Ok(Message::Binary(bytes)) => String::from_utf8_lossy(&bytes[..]).into_owned(),
                    Ok(_) => continue,
                    Err(_) => break,
                };
                if tx.send(Input::Message(text, None)).is_err() {
                    return;
                }
            }
            if tx.send(Input::Link(false)).is_err() {
                return;
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

pub fn spawn_replay(path: PathBuf, speed: f32, dry: bool, tx: Sender<Input>) {
    thread::spawn(move || {
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(err) => {
                eprintln!("replay: {}: {err}", path.display());
                let _ = tx.send(Input::Quit);
                return;
            }
        };
        let mut previous: Option<u64> = None;
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let Some((stamp, raw)) = line.split_once('\t') else {
                continue;
            };
            let stamp = stamp.parse::<u64>().ok();
            if let (false, Some(before), Some(now)) = (dry, previous, stamp) {
                let wait = now.saturating_sub(before).min(5000) as f32 / speed;
                thread::sleep(Duration::from_secs_f32(wait / 1000.0));
            }
            previous = stamp.or(previous);
            if tx.send(Input::Message(raw.to_owned(), previous)).is_err() {
                return;
            }
        }
        let _ = tx.send(Input::Quit);
    });
}

pub fn spawn_stdin(tx: Sender<Input>) {
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(Input::Test(line)).is_err() {
                return;
            }
        }
    });
}

fn trigger_effect(trigger: &TriggerPulse, amplitude: u8) -> TriggerEffect {
    match trigger.mode.as_str() {
        "feedback" => trigger_feedback(trigger.position, amplitude),
        _ => trigger_vibration(trigger.position, amplitude, trigger.frequency),
    }
}

fn switch(word: Option<&str>, current: bool) -> bool {
    match word {
        Some("on") => true,
        Some("off") => false,
        _ => !current,
    }
}

struct Engine {
    config: Config,
    config_path: PathBuf,
    config_modified: Option<SystemTime>,
    status: SharedStatus,
    output: Option<Output>,
    audio_error: Option<String>,
    audio_attempt: Option<Instant>,
    audio_default: bool,
    default_checked: Option<Instant>,
    dry: bool,
    active: bool,
    testing: bool,
    boost_on: bool,
    supersonic_on: bool,
    hid: Option<Sender<HidCommand>>,
    team: Option<TeamColors>,
    fired: HashMap<&'static str, Instant>,
    counts: BTreeMap<&'static str, u32>,
    started: Instant,
    checked: Instant,
}

impl Engine {
    fn new(
        config: Config,
        options: &Options,
        hid: Option<Sender<HidCommand>>,
        status: SharedStatus,
    ) -> Self {
        Self {
            config_modified: modified(&options.config_path),
            config,
            config_path: options.config_path.clone(),
            status,
            output: None,
            audio_error: None,
            audio_attempt: None,
            audio_default: false,
            default_checked: None,
            dry: options.dry,
            active: false,
            testing: false,
            boost_on: false,
            supersonic_on: false,
            hid,
            team: None,
            fired: HashMap::new(),
            counts: BTreeMap::new(),
            started: Instant::now(),
            checked: Instant::now() - Duration::from_secs(1),
        }
    }

    fn update(&self, change: impl FnOnce(&mut Status)) {
        if let Ok(mut status) = self.status.lock() {
            change(&mut status);
        }
    }

    fn log(&self, text: &str) {
        println!("[{:9.3}] {text}", self.started.elapsed().as_secs_f32());
        if self.dry {
            return;
        }
        let line = LogLine {
            at: unix_ms(),
            text: text.to_owned(),
        };
        self.update(|status| {
            status.log.push_back(line);
            while status.log.len() > LOG_LINES {
                status.log.pop_front();
            }
        });
    }

    fn send(&mut self, command: Command) {
        if let Some(output) = &mut self.output {
            output.send(command);
        }
    }

    fn send_hid(&mut self, command: HidCommand) {
        if let Some(hid) = &self.hid {
            let _ = hid.send(command);
        }
    }

    fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.send_hid(HidCommand::Enable(active));
        if active {
            self.audio_attempt = None;
            self.sync_light();
            self.sync_input();
            self.log("awake");
        } else {
            self.output = None;
            self.audio_error = None;
            self.audio_default = false;
            self.default_checked = None;
            self.boost_on = false;
            self.supersonic_on = false;
            self.send_hid(HidCommand::Hold(None));
            self.log("sleeping");
        }
        self.update(|status| {
            status.active = active;
            if !active {
                status.audio = None;
                status.audio_error = None;
                status.audio_default = false;
            }
        });
    }

    fn sync_layers(&mut self) {
        let supersonic = self.config.layers.supersonic.clone();
        let supersonic_gain = if self.supersonic_on && supersonic.enabled {
            supersonic.gain
        } else {
            0.0
        };
        self.send(Command::Layer {
            index: 1,
            freq: supersonic.freq,
            gain: supersonic_gain,
            attack_ms: supersonic.attack_ms,
            release_ms: supersonic.release_ms,
        });

        let layer = self.config.layers.boost.clone();
        let gain = if self.boost_on && layer.enabled {
            layer.gain
        } else {
            0.0
        };
        self.send(Command::Layer {
            index: 0,
            freq: layer.freq,
            gain,
            attack_ms: layer.attack_ms,
            release_ms: layer.release_ms,
        });

        let held = layer
            .trigger
            .filter(|_| self.boost_on && layer.enabled)
            .map(|trigger| {
                (
                    Side::parse(&trigger.side),
                    trigger_effect(&trigger, trigger.amplitude),
                )
            });
        self.send_hid(HidCommand::Hold(held));
    }

    fn sync_input(&mut self) {
        let watched = self.config.input.jump_button.as_deref().and_then(button);
        self.send_hid(HidCommand::Watch(watched));
    }

    fn sync_audio(&mut self) {
        self.send(Command::Master(self.config.master_gain));
        self.sync_layers();
    }

    fn sync_light(&mut self) {
        let team = self.team.filter(|_| self.config.hid.team_color);
        let base = team.map(|team| team.mine).or(self.config.hid.idle_color);
        let gamma = self.config.hid.light_gamma;
        self.send_hid(HidCommand::Base(base.map(|rgb| led_color(rgb, gamma))));
    }

    fn resolve_color(&self, color: &LightColor, scale: f32) -> Option<[u8; 3]> {
        let rgb = match color {
            LightColor::Rgb(rgb) => *rgb,
            LightColor::Named(name) => match name.as_str() {
                "team" => self.team?.mine,
                "opponent" => self.team?.other?,
                "white" => [255, 255, 255],
                "off" => [0, 0, 0],
                _ => return None,
            },
        };
        let rgb = led_color(rgb, self.config.hid.light_gamma);
        Some(rgb.map(|channel| (f32::from(channel) * scale.clamp(0.0, 1.0)).round() as u8))
    }

    fn play_hid(&mut self, effect: &Effect, scale: f32) {
        if let Some(trigger) = &effect.trigger {
            let amplitude = (f32::from(trigger.amplitude) * scale.clamp(0.0, 1.0))
                .round()
                .clamp(1.0, 8.0) as u8;
            self.send_hid(HidCommand::Trigger {
                side: Side::parse(&trigger.side),
                effect: trigger_effect(trigger, amplitude),
                ms: trigger.ms,
            });
        }
        if let Some(light) = &effect.lightbar {
            if let Some(color) = self.resolve_color(&light.color, light.scale) {
                self.send_hid(HidCommand::Light {
                    color,
                    ms: light.ms,
                    blink_ms: light.blink_ms,
                });
            }
        }
    }

    fn play(&mut self, name: &'static str, effect: Effect, scale: f32) {
        if !effect.enabled {
            return;
        }
        let now = Instant::now();
        let cooldown = Duration::from_millis(effect.cooldown_ms);
        if !self.dry
            && !self.testing
            && self
                .fired
                .get(name)
                .is_some_and(|last| now.duration_since(*last) < cooldown)
        {
            return;
        }
        self.fired.insert(name, now);
        *self.counts.entry(name).or_insert(0) += 1;
        self.log(&format!("{name} x{scale:.2}"));
        let pulses = effect
            .pattern
            .as_deref()
            .and_then(presets::pulses)
            .unwrap_or_else(|| effect.pulses.clone());
        for pulse in &pulses {
            self.send(Command::Pulse(Pulse {
                at_ms: pulse.at_ms,
                ms: pulse.ms,
                freq: pulse.freq,
                freq_end: pulse.freq_end.unwrap_or(pulse.freq),
                gain: pulse.gain * effect.gain * scale,
                attack_ms: pulse.attack_ms,
                release_ms: pulse.release_ms,
                pan: pulse.pan,
            }));
        }
        self.play_hid(&effect, scale);
    }

    fn fire(&mut self, trigger: Trigger) {
        let effects = self.config.effects.clone();
        match trigger {
            Trigger::Me(name) => {
                self.log(&format!("player: {name}"));
                self.update(|status| status.player = Some(name));
            }
            Trigger::Team(team) => {
                self.team = team;
                match team {
                    Some(team) => self.log(&format!("team color: {:?}", team.mine)),
                    None => self.log("team color: none"),
                }
                self.update(|status| status.team = team.map(|team| team.mine));
                self.sync_light();
            }
            Trigger::Hit { delta } => {
                if let Some(gain) = self.config.scales.hit_kmh.strength(delta) {
                    self.play("hit", effects.hit, gain);
                }
            }
            Trigger::OtherHit { delta } => {
                if let Some(gain) = self.config.scales.hit_kmh.strength(delta) {
                    self.play("other_hit", effects.other_hit, gain);
                }
            }
            Trigger::Crossbar { force } => {
                if let Some(gain) = self.config.scales.crossbar_force.strength(force) {
                    self.play("crossbar", effects.crossbar, gain);
                }
            }
            Trigger::Land { air_ms } => {
                if let Some(gain) = self.config.scales.land_air_ms.strength(air_ms) {
                    self.play("land", effects.land, gain);
                }
            }
            Trigger::Jump { air: false } => self.play("jump", effects.jump, 1.0),
            Trigger::Jump { air: true } => self.play("air_jump", effects.air_jump, 1.0),
            Trigger::Save => self.play("save", effects.save, 1.0),
            Trigger::Countdown => self.play("countdown", effects.countdown, 1.0),
            Trigger::RoundStart => {
                let ticking = self
                    .fired
                    .get("countdown")
                    .is_some_and(|fired| fired.elapsed() < Duration::from_millis(3200));
                if ticking {
                    self.send(Command::Silence);
                    self.sync_layers();
                }
                self.play("round_start", effects.round_start, 1.0);
            }
            Trigger::MatchEnd { won: true } => self.play("win", effects.win, 1.0),
            Trigger::MatchEnd { won: false } => self.play("loss", effects.loss, 1.0),
            Trigger::Supersonic(on) => {
                self.supersonic_on = on;
                if on {
                    *self.counts.entry("supersonic").or_insert(0) += 1;
                }
                self.sync_layers();
            }
            Trigger::Demo => self.play("demo", effects.demo, 1.0),
            Trigger::Demoed => self.play("demoed", effects.demoed, 1.0),
            Trigger::GoalFor { mine } => {
                let gain = if mine { self.config.scorer_gain } else { 1.0 };
                self.play("goal_for", effects.goal_for, gain);
            }
            Trigger::GoalAgainst => self.play("goal_against", effects.goal_against, 1.0),
            Trigger::Boost(on) => {
                self.boost_on = on;
                if on {
                    *self.counts.entry("boost").or_insert(0) += 1;
                }
                self.sync_layers();
            }
            Trigger::Silence => self.send(Command::Silence),
        }
    }

    fn test(&mut self, line: &str) -> bool {
        self.testing = true;
        let keep = self.run_test(line);
        self.testing = false;
        keep
    }

    fn run_test(&mut self, line: &str) -> bool {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("hit") => {
                let strength = words
                    .next()
                    .and_then(|value| value.parse::<f32>().ok())
                    .unwrap_or(1.0);
                self.fire(Trigger::Hit {
                    delta: strength * self.config.scales.hit_kmh.full,
                });
            }
            Some("other") => self.fire(Trigger::OtherHit {
                delta: self.config.scales.hit_kmh.full,
            }),
            Some("crossbar") => self.fire(Trigger::Crossbar {
                force: self.config.scales.crossbar_force.full,
            }),
            Some("land") => self.fire(Trigger::Land {
                air_ms: self.config.scales.land_air_ms.full,
            }),
            Some("jump") => self.fire(Trigger::Jump { air: false }),
            Some("airjump") => self.fire(Trigger::Jump { air: true }),
            Some("save") => self.fire(Trigger::Save),
            Some("countdown") => self.fire(Trigger::Countdown),
            Some("start") => self.fire(Trigger::RoundStart),
            Some("win") => self.fire(Trigger::MatchEnd { won: true }),
            Some("loss") => self.fire(Trigger::MatchEnd { won: false }),
            Some("super") => {
                let on = switch(words.next(), self.supersonic_on);
                self.fire(Trigger::Supersonic(on));
            }
            Some("demo") => self.fire(Trigger::Demo),
            Some("demoed") => self.fire(Trigger::Demoed),
            Some("goal") => self.fire(Trigger::GoalFor { mine: false }),
            Some("mygoal") => self.fire(Trigger::GoalFor { mine: true }),
            Some("against") => self.fire(Trigger::GoalAgainst),
            Some("boost") => {
                let on = switch(words.next(), self.boost_on);
                self.fire(Trigger::Boost(on));
            }
            Some("team") => {
                let team = match words.next() {
                    Some("blue") => Some((BLUE, ORANGE)),
                    Some("orange") => Some((ORANGE, BLUE)),
                    _ => None,
                };
                self.fire(Trigger::Team(team.map(|(mine, other)| TeamColors {
                    mine,
                    other: Some(other),
                })));
            }
            Some("silence") => {
                self.fire(Trigger::Supersonic(false));
                self.fire(Trigger::Boost(false));
                self.fire(Trigger::Silence);
            }
            Some("quit") => return false,
            Some(_) => println!("{HELP}"),
            None => {}
        }
        true
    }

    fn reload(&mut self) {
        self.config_modified = modified(&self.config_path);
        match Config::load(&self.config_path) {
            Ok(config) => {
                self.config = config;
                self.sync_audio();
                self.sync_light();
                self.sync_input();
                self.update(|status| status.config_error = None);
                self.log("config reloaded");
            }
            Err(err) => {
                let text = err.to_string();
                self.log(&format!("config error: {text}"));
                self.update(|status| status.config_error = Some(text));
            }
        }
    }

    fn housekeeping(&mut self) {
        if self.checked.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.checked = Instant::now();

        if modified(&self.config_path) != self.config_modified {
            self.reload();
        }

        if self.dry || !self.active {
            return;
        }
        if self.output.as_ref().is_some_and(Output::failed) {
            self.output = None;
            self.log("audio: device lost");
            self.update(|status| status.audio = None);
        }
        let retry = self
            .audio_attempt
            .is_none_or(|attempt| attempt.elapsed() >= Duration::from_secs(2));
        if self.output.is_none() && retry {
            self.audio_attempt = Some(Instant::now());
            match audio::open(&self.config.device) {
                Ok(output) => {
                    let description = output.description.clone();
                    self.log(&format!("audio: {description}"));
                    self.output = Some(output);
                    self.audio_error = None;
                    self.update(|status| {
                        status.audio = Some(description);
                        status.audio_error = None;
                    });
                    self.sync_audio();
                }
                Err(err) => {
                    let text = err.to_string();
                    if self.audio_error.as_deref() != Some(text.as_str()) {
                        self.log(&format!("audio: {text}"));
                        self.audio_error = Some(text.clone());
                        self.update(|status| status.audio_error = Some(text));
                    }
                }
            }
        }
        self.check_default();
    }

    fn check_default(&mut self) {
        let is_default = match &self.output {
            Some(output) => {
                if self
                    .default_checked
                    .is_some_and(|checked| checked.elapsed() < Duration::from_secs(2))
                {
                    return;
                }
                self.default_checked = Some(Instant::now());
                output.is_default()
            }
            None => {
                self.default_checked = None;
                false
            }
        };
        if self.audio_default == is_default {
            return;
        }
        self.audio_default = is_default;
        self.update(|status| status.audio_default = is_default);
        if is_default {
            self.log("audio: controller is the default Windows output");
        }
    }
}

pub fn run(
    config: Config,
    options: Options,
    tx: Sender<Input>,
    rx: Receiver<Input>,
    status: SharedStatus,
) -> Summary {
    let hid_worker = (!options.dry && config.hid.enabled).then(|| {
        hid::spawn(move |event| {
            let _ = tx.send(Input::Pad(event));
        })
    });
    let hid_commands = hid_worker.as_ref().map(|(commands, _)| commands.clone());

    let mut tracker = Tracker::new(config.player_name.clone());
    let mut engine = Engine::new(config, &options, hid_commands, status);
    let mut triggers = Vec::new();
    let mut parse_errors = 0u32;
    let mut last_message = Instant::now();
    let mut link = false;
    let mut awake_until: Option<Instant> = None;

    loop {
        let awake = awake_until.is_some_and(|until| Instant::now() < until);
        engine.set_active(options.always_on || link || awake);
        engine.housekeeping();
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Input::Message(text, stamp)) => {
                last_message = Instant::now();
                let now_ms = stamp.unwrap_or_else(|| engine.started.elapsed().as_millis() as u64);
                match protocol::parse(&text) {
                    Ok(message) => tracker.handle(message, now_ms, &mut triggers),
                    Err(err) => {
                        parse_errors += 1;
                        if parse_errors <= 5 {
                            engine.log(&format!("parse error: {err}"));
                        }
                    }
                }
            }
            Ok(Input::Link(up)) => {
                link = up;
                engine.update(|status| status.link = up);
                engine.log(if up {
                    "stats: connected"
                } else {
                    "stats: disconnected"
                });
                if !up {
                    tracker.reset(&mut triggers);
                    triggers.push(Trigger::Silence);
                }
            }
            Ok(Input::Pad(PadEvent::Pressed)) => {
                let now_ms = engine.started.elapsed().as_millis() as u64;
                tracker.jump(now_ms, &mut triggers);
            }
            Ok(Input::Pad(PadEvent::Link(up))) => {
                engine.update(|status| status.hid = up);
                engine.log(if up {
                    "hid: connected"
                } else {
                    "hid: disconnected"
                });
            }
            Ok(Input::Pad(PadEvent::Wireless(wireless))) => {
                engine.update(|status| status.wireless = wireless);
                if wireless {
                    engine.log("hid: controller is on Bluetooth, needs USB cable or DSX");
                }
            }
            Ok(Input::Test(line)) => {
                if !engine.test(&line) {
                    break;
                }
            }
            Ok(Input::Reload) => engine.reload(),
            Ok(Input::Wake) => awake_until = Some(Instant::now() + WAKE),
            Ok(Input::Rest) => awake_until = None,
            Ok(Input::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !options.dry
            && tracker.sustained()
            && last_message.elapsed() > Duration::from_millis(1500)
        {
            tracker.reset(&mut triggers);
        }
        for trigger in triggers.drain(..) {
            engine.fire(trigger);
        }
    }

    if options.linger {
        thread::sleep(Duration::from_millis(1500));
    }
    if let Some((commands, handle)) = hid_worker {
        let _ = commands.send(HidCommand::Quit);
        let _ = handle.join();
    }
    Summary {
        counts: engine.counts,
        parse_errors,
    }
}
