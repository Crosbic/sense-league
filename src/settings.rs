use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, FILETIME, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM},
        Graphics::{
            Dwm::{
                DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT,
                DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE,
                DwmExtendFrameIntoClientArea, DwmFlush, DwmSetWindowAttribute,
            },
            Gdi::{
                BeginPaint, ClientToScreen, EndPaint, GetMonitorInfoW, InvalidateRect,
                MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
                ScreenToClient,
            },
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        },
        UI::{
            Controls::{MARGINS, WM_MOUSELEAVE},
            HiDpi::{
                AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
            },
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent, VK_DOWN, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
                VK_UP,
            },
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
                DestroyMenu, DestroyWindow, GetClientRect, GetCursorPos, IDC_ARROW, IDYES,
                IsIconic, KillTimer, LoadCursorW, LoadIconW, MB_DEFBUTTON2, MB_ICONQUESTION,
                MB_YESNO, MF_BYCOMMAND, MF_STRING, MINMAXINFO, MessageBoxW, RegisterClassW,
                SPI_GETCLIENTAREAANIMATION, SW_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE,
                SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetTimer,
                SetWindowPos, ShowWindow, SystemParametersInfoW, TPM_NONOTIFY, TPM_RETURNCMD,
                TrackPopupMenu, WINDOW_EX_STYLE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
                WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO,
                WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
                WM_MOUSEWHEEL, WM_PAINT, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSW,
                WS_OVERLAPPEDWINDOW,
            },
        },
    },
    core::{BOOL, HSTRING, PCWSTR, Result, w},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

use crate::{
    autostart,
    config::{Config, Effect, Effects, LayerConfig, Layers, TriggerPulse},
    engine::{Input, LogLine, Status},
    lang::{self, LANGUAGES},
    paint::{Canvas, DARK, LIGHT, Painter, Palette, Rect, Style},
    presets,
    tray::{self, Context, TITLE},
    update::{Problem, Stage},
};

const CLASS: PCWSTR = w!("SenseLeagueSettings");
const SIZE: (f32, f32) = (900.0, 740.0);
const MIN_SIZE: (f32, f32) = (740.0, 460.0);
const SIDE: f32 = 248.0;
const HEADER: f32 = 52.0;
const COLUMN: f32 = 600.0;
const PAD: f32 = 28.0;
const INSET: f32 = 16.0;
const LABEL: f32 = 150.0;
const VALUE: f32 = 64.0;
const ROW: f32 = 44.0;
const TOGGLE: (f32, f32) = (40.0, 20.0);
const WHITE: u32 = 0xFFFFFFFF;
const BLACK: u32 = 0xFF000000;
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ACCENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const TICK_TIMER: usize = 1;
const SAVE_TIMER: usize = 2;
const TICK_MS: u32 = 500;
const SAVE_MS: u32 = 150;

struct EventMeta {
    key: &'static str,
    test: &'static str,
    get: fn(&mut Effects) -> &mut Effect,
}

struct LayerMeta {
    test: &'static str,
    trigger: bool,
    get: fn(&mut Layers) -> &mut LayerConfig,
}

macro_rules! event {
    ($field:ident, $test:literal) => {
        EventMeta {
            key: stringify!($field),
            test: $test,
            get: |effects| &mut effects.$field,
        }
    };
}

const EVENTS: [EventMeta; 15] = [
    event!(hit, "hit 1"),
    event!(other_hit, "other"),
    event!(jump, "jump"),
    event!(air_jump, "airjump"),
    event!(land, "land"),
    event!(crossbar, "crossbar"),
    event!(save, "save"),
    event!(demo, "demo"),
    event!(demoed, "demoed"),
    event!(goal_for, "mygoal"),
    event!(goal_against, "against"),
    event!(countdown, "countdown"),
    event!(round_start, "start"),
    event!(win, "win"),
    event!(loss, "loss"),
];

const LAYERS: [LayerMeta; 2] = [
    LayerMeta {
        test: "boost",
        trigger: true,
        get: |layers| &mut layers.boost,
    },
    LayerMeta {
        test: "super",
        trigger: false,
        get: |layers| &mut layers.supersonic,
    },
];

const MODES: [&str; 3] = ["none", "vibration", "feedback"];
const SIDES: [&str; 4] = ["auto", "r2", "l2", "both"];
const BUTTONS: [&str; 9] = [
    "", "cross", "circle", "square", "triangle", "l1", "r1", "l3", "r3",
];
const PROGRAM: [Page; 2] = [Page::General, Page::Status];
const GEAR: &str = "\u{E713}";
const GLIDE: f32 = 0.06;
const FLIP: f32 = 0.045;
const FIRST_FRAME: Duration = Duration::from_millis(8);
const LONGEST_FRAME: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    Event(usize),
    Layer(usize),
    General,
    Status,
}

impl Page {
    fn listed() -> Vec<Self> {
        (0..EVENTS.len())
            .map(Self::Event)
            .chain((0..LAYERS.len()).map(Self::Layer))
            .collect()
    }

    fn title(self) -> &'static str {
        let text = lang::text();
        match self {
            Self::Event(index) => text.events[index].0,
            Self::Layer(index) => text.layers[index].0,
            Self::General => text.general,
            Self::Status => text.status,
        }
    }

    fn hint(self) -> &'static str {
        let text = lang::text();
        match self {
            Self::Event(index) => text.events[index].1,
            Self::Layer(index) => text.layers[index].1,
            Self::General | Self::Status => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Id {
    Nav(Page),
    Gear,
    Enable(Page),
    Pattern,
    Gain,
    Freq,
    TriggerMode,
    TriggerForce,
    TriggerSide,
    Test,
    Master,
    Scorer,
    WeakHits,
    TeamColor,
    JumpButton,
    Language,
    Autostart,
    Transparency,
    SystemAccent,
    Updates,
    Update,
    News,
    Reset,
}

#[derive(Clone, Copy)]
struct Range {
    min: f32,
    max: f32,
    step: f32,
}

impl Range {
    fn of(id: Id) -> Option<Self> {
        let (min, max, step) = match id {
            Id::Gain => (0.0, 2.0, 0.05),
            Id::Freq => (30.0, 250.0, 5.0),
            Id::TriggerForce => (1.0, 8.0, 1.0),
            Id::Master => (0.0, 2.0, 0.05),
            Id::Scorer => (1.0, 2.0, 0.05),
            Id::WeakHits => (0.0, 20.0, 1.0),
            _ => return None,
        };
        Some(Self { min, max, step })
    }

    fn fraction(self, value: f32) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    fn snap(self, value: f32) -> f32 {
        let steps = ((value - self.min) / self.step).round();
        let value = (self.min + steps * self.step).clamp(self.min, self.max);
        (value * 100.0).round() / 100.0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pane {
    Header,
    Side,
    Main,
}

#[derive(Clone, Copy)]
enum Ink {
    Text,
    Muted,
    Off,
    Green,
    Orange,
    Red,
}

enum Kind {
    Text(String, Style, Ink),
    Panel,
    Divider,
    Dot(Ink),
    Nav(&'static str, bool),
    Tab(&'static str, bool),
    Gear(bool),
    Toggle(bool),
    Slider { fraction: f32, orange: bool },
    Select(String),
    Button(String),
}

struct Item {
    id: Option<Id>,
    rect: Rect,
    kind: Kind,
    pane: Pane,
    dims: bool,
}

enum After {
    Nothing,
    Menu(Id),
    Reset,
}

struct Settings {
    window: HWND,
    painter: Option<Painter>,
    context: Context,
    config: Config,
    config_error: Option<String>,
    save_error: Option<String>,
    status: Status,
    stage: Stage,
    autostart: bool,
    page: Page,
    items: Vec<Item>,
    side: Rect,
    main: Rect,
    heights: (f32, f32),
    scroll: (f32, f32),
    goal: (f32, f32),
    frame: Option<Instant>,
    animated: bool,
    toggles: Vec<(Id, f32)>,
    listed: Page,
    scale: f32,
    palette: Palette,
    backdrop: bool,
    glass: bool,
    hover: Option<Id>,
    pressed: Option<Id>,
    focus: Option<Id>,
    keyboard: bool,
    holding: Option<&'static str>,
    tracking: bool,
    dirty: bool,
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

fn with<T>(action: impl FnOnce(&mut Settings) -> T) -> Option<T> {
    SETTINGS.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut settings| settings.as_mut().map(action))
    })
}

pub fn show(context: &Context) {
    let window = match with(|settings| settings.window) {
        Some(window) => window,
        None => match open(context) {
            Ok(window) => window,
            Err(error) => {
                println!("settings: {error}");
                return;
            }
        },
    };
    unsafe {
        let command = if IsIconic(window).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOWNORMAL
        };
        let _ = ShowWindow(window, command);
        let _ = SetForegroundWindow(window);
    }
    tray::refresh();
}

pub fn show_general(context: &Context) {
    show(context);
    with(|settings| settings.go(Page::General));
}

pub fn close() {
    let Some(mut settings) = SETTINGS.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut settings| settings.take())
    }) else {
        return;
    };
    settings.release();
    settings.save();
    settings.send(Input::Rest);
    let window = settings.window;
    drop(settings);
    let _ = unsafe { DestroyWindow(window) };
    tray::refresh();
}

pub fn is_open() -> bool {
    with(|_| ()).is_some()
}

fn open(context: &Context) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(instance.into()), PCWSTR(1 as _)).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let rect = initial_rect();
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &HSTRING::from(TITLE),
            WS_OVERLAPPEDWINDOW,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let painter = match Painter::new() {
            Ok(painter) => painter,
            Err(error) => {
                let _ = DestroyWindow(window);
                return Err(error);
            }
        };
        let (config, config_error) = match Config::load(&context.config_path) {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error.to_string())),
        };
        lang::choose(config.look.language.as_deref());
        let mut settings = Settings {
            window,
            painter: Some(painter),
            context: context.clone(),
            config,
            config_error,
            save_error: None,
            status: Status::default(),
            stage: Stage::default(),
            autostart: false,
            page: Page::Event(0),
            items: Vec::new(),
            side: Rect::default(),
            main: Rect::default(),
            heights: (0.0, 0.0),
            scroll: (0.0, 0.0),
            goal: (0.0, 0.0),
            frame: None,
            animated: true,
            toggles: Vec::new(),
            listed: Page::Event(0),
            scale: GetDpiForWindow(window) as f32 / 96.0,
            palette: DARK,
            backdrop: dwm(window, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_NONE),
            glass: false,
            hover: None,
            pressed: None,
            focus: None,
            keyboard: false,
            holding: None,
            tracking: false,
            dirty: false,
        };
        settings.restyle();
        settings.tick();
        SETTINGS.set(Some(settings));
        SetTimer(Some(window), TICK_TIMER, TICK_MS, None);
        Ok(window)
    }
}

fn initial_rect() -> RECT {
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let pixels = |length: f32| (length * dpi as f32 / 96.0).round() as i32;
        let mut frame = RECT {
            right: pixels(SIZE.0),
            bottom: pixels(SIZE.1),
            ..Default::default()
        };
        let _ = AdjustWindowRectExForDpi(
            &mut frame,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE(0),
            dpi,
        );
        let work = info.rcWork;
        let width = (frame.right - frame.left).min(work.right - work.left);
        let height = (frame.bottom - frame.top).min(work.bottom - work.top);
        let left = work.left + (work.right - work.left - width) / 2;
        let top = work.top + (work.bottom - work.top - height) / 2;
        RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }
}

fn dwm<T>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> bool {
    let result = unsafe {
        DwmSetWindowAttribute(
            window,
            attribute,
            value as *const T as _,
            size_of::<T>() as u32,
        )
    };
    result.is_ok()
}

fn personalize(name: &str) -> Option<u32> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(PERSONALIZE)
        .and_then(|key| key.get_value(name))
        .ok()
}

fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&raw mut enabled as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    enabled.as_bool()
}

fn mix(from: u32, to: u32, share: f32) -> u32 {
    let (from, to) = (from.to_be_bytes(), to.to_be_bytes());
    u32::from_be_bytes(std::array::from_fn(|index| {
        let (from, to) = (f32::from(from[index]), f32::from(to[index]));
        (from + (to - from) * share).round() as u8
    }))
}

fn system_accent(light: bool) -> Option<u32> {
    let shades = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(ACCENT)
        .and_then(|key| key.get_raw_value("AccentPalette"))
        .ok()?;
    let start = if light { 16 } else { 4 };
    match shades.bytes.get(start..start + 3)? {
        &[red, green, blue] => Some(u32::from_be_bytes([0xFF, red, green, blue])),
        _ => None,
    }
}

fn local_time(unix_ms: u64) -> String {
    let ticks = (unix_ms + 11_644_473_600_000) * 10_000;
    let stamp = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut universal, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let converted = unsafe {
        FileTimeToSystemTime(&stamp, &mut universal)
            .and_then(|()| SystemTimeToTzSpecificLocalTime(None, &universal, &mut local))
    };
    match converted {
        Ok(()) => format!(
            "{:02}:{:02}:{:02}",
            local.wHour, local.wMinute, local.wSecond
        ),
        Err(_) => String::new(),
    }
}

fn log_text(line: &LogLine) -> String {
    let text = lang::text();
    line.text
        .split_once(" x")
        .and_then(|(name, strength)| {
            let index = EVENTS.iter().position(|event| event.key == name)?;
            let strength: f32 = strength.parse().ok()?;
            Some(format!(
                "{} · {:.0}%",
                text.events[index].0,
                strength * 100.0
            ))
        })
        .unwrap_or_else(|| text.message(&line.text))
}

fn named(ids: &[&str], titles: &[&str], current: &str) -> (Vec<String>, usize) {
    let index = ids.iter().position(|id| *id == current);
    let titles = titles.iter().map(|title| (*title).to_string()).collect();
    (titles, index.unwrap_or(0))
}

impl Settings {
    fn invalidate(&self) {
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    fn measure(&self, text: &str, style: Style, width: f32) -> (f32, f32) {
        self.painter
            .as_ref()
            .map(|painter| painter.measure(text, style, width))
            .unwrap_or_default()
    }

    fn restyle(&mut self) {
        self.animated = animations_enabled();
        let light = personalize("AppsUseLightTheme") == Some(1);
        self.glass = self.backdrop
            && self.config.look.transparency
            && personalize("EnableTransparency") != Some(0);
        self.palette = if light { LIGHT } else { DARK };
        if self.config.look.system_accent
            && let Some(accent) = system_accent(light)
        {
            self.palette.accent = accent;
            self.palette.on_accent = if light { WHITE } else { BLACK };
        }
        dwm(
            self.window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &BOOL::from(!light),
        );
        let [_, red, green, blue] = self.palette.background.to_be_bytes();
        let (caption, kind, edge) = if self.glass {
            (DWMWA_COLOR_DEFAULT, DWMSBT_MAINWINDOW, -1)
        } else {
            let caption = u32::from_be_bytes([0, blue, green, red]);
            (caption, DWMSBT_NONE, 0)
        };
        dwm(self.window, DWMWA_CAPTION_COLOR, &COLORREF(caption));
        dwm(self.window, DWMWA_SYSTEMBACKDROP_TYPE, &kind);
        let margins = MARGINS {
            cxLeftWidth: edge,
            cxRightWidth: edge,
            cyTopHeight: edge,
            cyBottomHeight: edge,
        };
        let _ = unsafe { DwmExtendFrameIntoClientArea(self.window, &margins) };
        self.invalidate();
    }

    fn send(&self, input: Input) {
        let _ = self.context.inputs.send(input);
    }

    fn test(&self, command: impl Into<String>) {
        self.send(Input::Wake);
        self.send(Input::Test(command.into()));
    }

    fn tick(&mut self) {
        if !unsafe { IsIconic(self.window) }.as_bool() {
            self.send(Input::Wake);
        }
        let status = self
            .context
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default();
        let autostart = autostart::enabled(&self.context.config_path);
        let stage = self.context.updater.stage();
        if status != self.status || autostart != self.autostart || stage != self.stage {
            self.status = status;
            self.stage = stage;
            self.autostart = autostart;
            self.invalidate();
        }
    }

    fn changed(&mut self) {
        if !self.dirty {
            self.dirty = true;
            unsafe { SetTimer(Some(self.window), SAVE_TIMER, SAVE_MS, None) };
        }
        self.invalidate();
    }

    fn save(&mut self) {
        let _ = unsafe { KillTimer(Some(self.window), SAVE_TIMER) };
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        match self.config.save(&self.context.config_path) {
            Ok(()) => {
                self.save_error = None;
                self.config_error = None;
                self.send(Input::Reload);
            }
            Err(error) => self.save_error = Some(error.to_string()),
        }
        self.invalidate();
    }

    fn effect(&mut self) -> Option<&mut Effect> {
        match self.page {
            Page::Event(index) => Some((EVENTS[index].get)(&mut self.config.effects)),
            _ => None,
        }
    }

    fn layer(&mut self) -> Option<&mut LayerConfig> {
        match self.page {
            Page::Layer(index) => Some((LAYERS[index].get)(&mut self.config.layers)),
            _ => None,
        }
    }

    fn trigger(&mut self) -> Option<&mut Option<TriggerPulse>> {
        match self.page {
            Page::Event(_) => self.effect().map(|effect| &mut effect.trigger),
            Page::Layer(_) => self.layer().map(|layer| &mut layer.trigger),
            _ => None,
        }
    }

    fn default_trigger(&self) -> TriggerPulse {
        let mut defaults = Config::default();
        match self.page {
            Page::Event(index) => (EVENTS[index].get)(&mut defaults.effects).trigger.take(),
            Page::Layer(index) => (LAYERS[index].get)(&mut defaults.layers).trigger.take(),
            _ => None,
        }
        .unwrap_or(TriggerPulse {
            amplitude: 6,
            frequency: 45,
            ms: 150,
            ..TriggerPulse::default()
        })
    }

    fn enabled(&mut self, page: Page) -> Option<&mut bool> {
        match page {
            Page::Event(index) => Some(&mut (EVENTS[index].get)(&mut self.config.effects).enabled),
            Page::Layer(index) => Some(&mut (LAYERS[index].get)(&mut self.config.layers).enabled),
            _ => None,
        }
    }

    fn value(&mut self, id: Id) -> f32 {
        match id {
            Id::Gain => match self.page {
                Page::Layer(_) => self.layer().map(|layer| layer.gain),
                _ => self.effect().map(|effect| effect.gain),
            },
            Id::Freq => self.layer().map(|layer| layer.freq),
            Id::TriggerForce => self
                .trigger()
                .and_then(|trigger| trigger.as_ref().map(|t| f32::from(t.amplitude))),
            Id::Master => Some(self.config.master_gain),
            Id::Scorer => Some(self.config.scorer_gain),
            Id::WeakHits => Some(self.config.scales.hit_kmh.min),
            _ => None,
        }
        .unwrap_or(0.0)
    }

    fn range(&self, id: Id) -> Option<Range> {
        let mut range = Range::of(id)?;
        if id == Id::Gain && matches!(self.page, Page::Layer(_)) {
            range.max = 1.0;
            range.step = 0.01;
        }
        Some(range)
    }

    fn set_value(&mut self, id: Id, value: f32) {
        let Some(range) = self.range(id) else { return };
        let value = range.snap(value);
        if value == self.value(id) {
            return;
        }
        match id {
            Id::Gain => {
                if let Some(layer) = self.layer() {
                    layer.gain = value;
                } else if let Some(effect) = self.effect() {
                    effect.gain = value;
                }
            }
            Id::Freq => {
                if let Some(layer) = self.layer() {
                    layer.freq = value;
                }
            }
            Id::TriggerForce => {
                if let Some(Some(trigger)) = self.trigger() {
                    trigger.amplitude = value as u8;
                }
            }
            Id::Master => self.config.master_gain = value,
            Id::Scorer => self.config.scorer_gain = value,
            Id::WeakHits => self.config.scales.hit_kmh.min = value,
            _ => return,
        }
        self.changed();
    }

    fn value_text(&mut self, id: Id) -> String {
        let text = lang::text();
        let value = self.value(id);
        match id {
            Id::Freq => format!("{value:.0} {}", text.hertz),
            Id::TriggerForce => format!("{value:.0}"),
            Id::Scorer => format!("×{value:.2}"),
            Id::WeakHits if value == 0.0 => text.weak_all.to_string(),
            Id::WeakHits => format!("{} {value:.0}", text.weak_from),
            _ => format!("{:.0}%", value * 100.0),
        }
    }

    fn patterns(&mut self) -> (Vec<(Option<String>, String)>, usize) {
        let text = lang::text();
        let mut options: Vec<(Option<String>, String)> = presets::patterns()
            .into_iter()
            .zip(text.patterns)
            .map(|(pattern, title)| (Some(pattern.id.to_string()), title.to_string()))
            .collect();
        let Some(effect) = self.effect() else {
            return (options, 0);
        };
        let custom = !effect.pulses.is_empty();
        let known = options
            .iter()
            .position(|(id, _)| id.is_some() && *id == effect.pattern);
        match known {
            Some(index) => {
                if custom {
                    options.push((None, text.custom_pattern.to_string()));
                }
                (options, index)
            }
            None => {
                let title = if custom {
                    text.custom_pattern
                } else {
                    text.no_pattern
                };
                options.insert(0, (None, title.to_string()));
                (options, 0)
            }
        }
    }

    fn options(&mut self, id: Id) -> (Vec<String>, usize) {
        let text = lang::text();
        match id {
            Id::Pattern => {
                let (options, index) = self.patterns();
                (options.into_iter().map(|(_, title)| title).collect(), index)
            }
            Id::TriggerMode => {
                let mode = self
                    .trigger()
                    .and_then(|trigger| trigger.as_ref().map(|t| t.mode.clone()));
                match mode {
                    None => named(&MODES, &text.trigger_modes, "none"),
                    Some(mode) if mode == "feedback" => {
                        named(&MODES, &text.trigger_modes, "feedback")
                    }
                    Some(_) => named(&MODES, &text.trigger_modes, "vibration"),
                }
            }
            Id::TriggerSide => {
                let side = self
                    .trigger()
                    .and_then(|trigger| trigger.as_ref().map(|t| t.side.to_lowercase()));
                named(
                    &SIDES,
                    &text.trigger_sides,
                    side.as_deref().unwrap_or("auto"),
                )
            }
            Id::JumpButton => {
                let button = self.config.input.jump_button.as_deref().unwrap_or("");
                named(&BUTTONS, &text.jump_buttons, &button.to_lowercase())
            }
            Id::Language => {
                let mut titles = vec![text.system_language.to_string()];
                titles.extend(LANGUAGES.iter().map(|language| language.name.to_string()));
                let chosen = lang::position(self.config.look.language.as_deref());
                (titles, chosen.map_or(0, |index| index + 1))
            }
            _ => (Vec::new(), 0),
        }
    }

    fn choose(&mut self, id: Id, index: usize) {
        match id {
            Id::Pattern => {
                let (options, _) = self.patterns();
                let Some((pattern, _)) = options.into_iter().nth(index) else {
                    return;
                };
                if let Some(effect) = self.effect() {
                    effect.pattern = pattern;
                }
                self.changed();
                self.save();
                self.press_test();
            }
            Id::TriggerMode => {
                let mode = MODES[index];
                let fallback = self.default_trigger();
                if let Some(trigger) = self.trigger() {
                    if mode == "none" {
                        *trigger = None;
                    } else {
                        trigger.get_or_insert(fallback).mode = mode.to_string();
                    }
                }
                self.changed();
            }
            Id::TriggerSide => {
                if let Some(Some(trigger)) = self.trigger() {
                    trigger.side = SIDES[index].to_string();
                }
                self.changed();
            }
            Id::JumpButton => {
                let button = BUTTONS[index];
                self.config.input.jump_button = (!button.is_empty()).then(|| button.to_string());
                self.changed();
            }
            Id::Language => {
                let language = index.checked_sub(1).and_then(|index| LANGUAGES.get(index));
                self.config.look.language = language.map(|language| language.code.to_string());
                lang::choose(self.config.look.language.as_deref());
                self.changed();
            }
            _ => {}
        }
    }

    fn press_test(&mut self) {
        self.save();
        match self.page {
            Page::Event(index) => self.test(EVENTS[index].test),
            Page::Layer(index) if self.holding.is_none() => {
                let command = LAYERS[index].test;
                self.holding = Some(command);
                self.test(format!("{command} on"));
            }
            _ => {}
        }
    }

    fn release(&mut self) {
        if let Some(command) = self.holding.take() {
            self.test(format!("{command} off"));
            self.invalidate();
        }
    }

    fn go(&mut self, page: Page) {
        self.release();
        if self.page != page {
            self.page = page;
            self.scroll.1 = 0.0;
            self.goal.1 = 0.0;
            if !PROGRAM.contains(&page) {
                self.listed = page;
            }
        }
        self.focus = Some(Id::Nav(page));
        self.invalidate();
    }

    fn activate(&mut self, id: Id) -> After {
        match id {
            Id::Nav(page) => self.go(page),
            Id::Gear if PROGRAM.contains(&self.page) => self.go(self.listed),
            Id::Gear => self.go(Page::General),
            Id::Enable(page) => {
                if let Some(enabled) = self.enabled(page) {
                    *enabled = !*enabled;
                }
                self.changed();
            }
            Id::TeamColor => {
                self.config.hid.team_color = !self.config.hid.team_color;
                self.changed();
            }
            Id::Transparency => {
                self.config.look.transparency = !self.config.look.transparency;
                self.restyle();
                self.changed();
            }
            Id::SystemAccent => {
                self.config.look.system_accent = !self.config.look.system_accent;
                self.restyle();
                self.changed();
            }
            Id::Updates => {
                self.config.update.check = !self.config.update.check;
                self.context.updater.automatic(self.config.update.check);
                self.changed();
            }
            Id::Update => {
                self.context.updater.advance();
                self.tick();
            }
            Id::News => {
                if let Some(release) = self.stage.release() {
                    let page = HSTRING::from(&release.page);
                    unsafe { ShellExecuteW(None, w!("open"), &page, None, None, SW_SHOWNORMAL) };
                }
            }
            Id::Autostart => {
                let path = self.context.config_path.clone();
                match autostart::set(!self.autostart, &path) {
                    Ok(()) => self.save_error = None,
                    Err(error) => self.save_error = Some(error.to_string()),
                }
                self.autostart = autostart::enabled(&path);
                self.invalidate();
            }
            Id::Test if matches!(self.page, Page::Event(_)) => self.press_test(),
            Id::Pattern | Id::TriggerMode | Id::TriggerSide | Id::JumpButton | Id::Language => {
                return After::Menu(id);
            }
            Id::Reset => return After::Reset,
            _ => {}
        }
        After::Nothing
    }

    fn reset(&mut self) {
        let defaults = Config::default();
        self.config = Config {
            stats_url: std::mem::take(&mut self.config.stats_url),
            device: std::mem::take(&mut self.config.device),
            player_name: self.config.player_name.take(),
            look: self.config.look.clone(),
            update: self.config.update.clone(),
            ..defaults
        };
        self.changed();
    }

    fn push(&mut self, pane: Pane, id: Option<Id>, rect: Rect, kind: Kind, dims: bool) {
        self.items.push(Item {
            id,
            rect,
            kind,
            pane,
            dims,
        });
    }

    fn text(&mut self, pane: Pane, rect: Rect, text: impl Into<String>, style: Style, ink: Ink) {
        self.push(pane, None, rect, Kind::Text(text.into(), style, ink), false);
    }

    fn slider(&mut self, label: &str, id: Id, x: f32, y: f32, w: f32, dims: bool) -> f32 {
        let fraction = match self.range(id) {
            Some(range) => range.fraction(self.value(id)),
            None => 0.0,
        };
        let text = self.value_text(id);
        let orange = id == Id::TriggerForce;
        let label_rect = Rect::new(x + INSET, y, LABEL, ROW);
        let track = Rect::new(x + INSET + LABEL, y, w - LABEL - VALUE - INSET * 2.0, ROW);
        let value_rect = Rect::new(track.right(), y, VALUE, ROW);
        let label = Kind::Text(label.to_string(), Style::Body, Ink::Text);
        self.push(Pane::Main, None, label_rect, label, dims);
        self.push(
            Pane::Main,
            Some(id),
            track,
            Kind::Slider { fraction, orange },
            dims,
        );
        let value = Kind::Text(text, Style::Value, Ink::Text);
        self.push(Pane::Main, None, value_rect, value, dims);
        y + ROW
    }

    fn select(&mut self, label: &str, id: Id, x: f32, y: f32, w: f32, dims: bool) -> f32 {
        let (options, index) = self.options(id);
        let current = options.into_iter().nth(index).unwrap_or_default();
        let label_rect = Rect::new(x + INSET, y, LABEL, ROW);
        let rect = Rect::new(
            x + INSET + LABEL,
            y + 6.0,
            w - LABEL - INSET * 2.0,
            ROW - 12.0,
        );
        let label = Kind::Text(label.to_string(), Style::Body, Ink::Text);
        self.push(Pane::Main, None, label_rect, label, dims);
        self.push(Pane::Main, Some(id), rect, Kind::Select(current), dims);
        y + ROW
    }

    fn switch(&mut self, title: &str, hint: &str, id: Id, x: f32, y: f32, w: f32) -> f32 {
        let on = match id {
            Id::Autostart => self.autostart,
            Id::Transparency => self.config.look.transparency,
            Id::SystemAccent => self.config.look.system_accent,
            Id::Updates => self.config.update.check,
            _ => self.config.hid.team_color,
        };
        let width = w - INSET * 3.0 - TOGGLE.0;
        let title_rect = Rect::new(x + INSET, y + 8.0, width, 20.0);
        let hint_rect = Rect::new(x + INSET, y + 29.0, width, 16.0);
        let rect = Rect::new(
            x + w - INSET - TOGGLE.0,
            y + (56.0 - TOGGLE.1) / 2.0,
            TOGGLE.0,
            TOGGLE.1,
        );
        self.text(Pane::Main, title_rect, title, Style::Body, Ink::Text);
        self.text(Pane::Main, hint_rect, hint, Style::Caption, Ink::Muted);
        self.push(Pane::Main, Some(id), rect, Kind::Toggle(on), false);
        y + 56.0
    }

    fn panel(&mut self, x: f32, y: f32, w: f32, fill: impl FnOnce(&mut Self, f32) -> f32) -> f32 {
        let index = self.items.len();
        self.push(Pane::Main, None, Rect::default(), Kind::Panel, false);
        let bottom = fill(self, y + 8.0) + 8.0;
        self.items[index].rect = Rect::new(x, y, w, bottom - y);
        bottom + 14.0
    }

    fn divider(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let rect = Rect::new(x + INSET, y + 6.0, w - INSET * 2.0, 1.0);
        self.push(Pane::Main, None, rect, Kind::Divider, false);
        y + 13.0
    }

    fn layout(&mut self) {
        let mut client = RECT::default();
        let _ = unsafe { GetClientRect(self.window, &mut client) };
        let width = client.right as f32 / self.scale;
        let height = client.bottom as f32 / self.scale;
        self.items.clear();

        let top = self.layout_header(width);
        self.side = Rect::new(0.0, top, SIDE, (height - top).max(0.0));
        self.main = Rect::new(SIDE, top, (width - SIDE).max(0.0), (height - top).max(0.0));

        self.limit_scroll();
        let snap = |value: f32| (value * self.scale).round() / self.scale;
        let (side, main) = (snap(self.scroll.0), snap(self.scroll.1));
        self.heights.0 = self.layout_side(side) + side - top;
        self.heights.1 = self.layout_main(main) + main - top;
    }

    fn limit_scroll(&mut self) {
        let side = (self.heights.0 - self.side.h).max(0.0);
        let main = (self.heights.1 - self.main.h).max(0.0);
        for scroll in [&mut self.scroll, &mut self.goal] {
            scroll.0 = scroll.0.clamp(0.0, side);
            scroll.1 = scroll.1.clamp(0.0, main);
        }
    }

    fn elapsed(&mut self) -> f32 {
        let now = Instant::now();
        self.frame
            .replace(now)
            .map_or(FIRST_FRAME, |last| now - last)
            .min(LONGEST_FRAME)
            .as_secs_f32()
    }

    fn share(&self, passed: f32, pace: f32) -> f32 {
        if self.animated {
            1.0 - (-passed / pace).exp()
        } else {
            1.0
        }
    }

    fn glide_toggles(&mut self, passed: f32) -> bool {
        let share = self.share(passed, FLIP);
        let mut moving = false;
        let mut seen = Vec::new();
        for item in &self.items {
            let (Some(id), Kind::Toggle(on)) = (item.id, &item.kind) else {
                continue;
            };
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let target = if *on { 1.0 } else { 0.0 };
            match self.toggles.iter_mut().find(|(known, _)| *known == id) {
                Some((_, value)) if *value != target => {
                    *value += (target - *value) * share;
                    if (target - *value).abs() < 0.01 {
                        *value = target;
                    }
                    moving = true;
                }
                Some(_) => {}
                None => self.toggles.push((id, target)),
            }
        }
        moving
    }

    fn toggled(&self, id: Option<Id>) -> f32 {
        self.toggles
            .iter()
            .find(|(known, _)| Some(*known) == id)
            .map_or(1.0, |(_, value)| *value)
    }

    fn glide_scroll(&mut self, passed: f32) -> bool {
        if self.scroll == self.goal {
            return false;
        }
        let share = self.share(passed, GLIDE);
        let advance = |from: f32, to: f32| {
            let next = from + (to - from) * share;
            if (to - next).abs() < 0.5 { to } else { next }
        };
        self.scroll.0 = advance(self.scroll.0, self.goal.0);
        self.scroll.1 = advance(self.scroll.1, self.goal.1);
        true
    }

    fn layout_header(&mut self, width: f32) -> f32 {
        let text = lang::text();
        let status = &self.status;
        let game = if status.link {
            (text.game_connected, Ink::Green)
        } else {
            (text.game_off, Ink::Off)
        };
        let haptics = if status.audio.is_some() {
            (text.haptics_working, Ink::Green)
        } else if status.audio_error.is_some() {
            (text.haptics_missing, Ink::Red)
        } else {
            (text.haptics_waiting, Ink::Off)
        };
        let triggers = if status.hid {
            (text.triggers_working, Ink::Green)
        } else {
            (text.triggers_waiting, Ink::Off)
        };
        let mut banners = Vec::new();
        if let Some(error) = self.config_error.as_ref().or(status.config_error.as_ref()) {
            banners.push(((text.config_error)(error), Ink::Red));
        }
        if let Some(error) = &self.save_error {
            banners.push(((text.save_error)(error), Ink::Red));
        }
        if status.wireless && !status.hid {
            banners.push((text.bluetooth.to_string(), Ink::Red));
        }
        if status.audio_default {
            banners.push((text.default_output.to_string(), Ink::Orange));
        }

        let mut x = 20.0;
        for (text, ink) in [game, haptics, triggers] {
            let (length, _) = self.measure(text, Style::Body, 1000.0);
            let dot = Rect::new(x, HEADER / 2.0 - 4.0, 8.0, 8.0);
            self.push(Pane::Header, None, dot, Kind::Dot(ink), false);
            let rect = Rect::new(x + 16.0, 0.0, length + 4.0, HEADER);
            self.text(Pane::Header, rect, text, Style::Body, Ink::Text);
            x += length + 44.0;
        }
        let gear = Rect::new(width - 52.0, (HEADER - 36.0) / 2.0, 36.0, 36.0);
        let kind = Kind::Gear(PROGRAM.contains(&self.page));
        self.push(Pane::Header, Some(Id::Gear), gear, kind, false);
        let mut y = HEADER;
        for (text, ink) in banners {
            let (_, height) = self.measure(&text, Style::Note, width - 56.0);
            let dot = Rect::new(20.0, y + 5.0, 8.0, 8.0);
            self.push(Pane::Header, None, dot, Kind::Dot(ink), false);
            let rect = Rect::new(36.0, y, width - 56.0, height + 2.0);
            self.text(Pane::Header, rect, text, Style::Note, Ink::Text);
            y += height + 12.0;
        }
        if self.stage.release().is_some() || self.stage == Stage::Ready {
            let (notice, ink) = self.update_state();
            let (length, _) = self.measure(&notice, Style::Body, 1000.0);
            let length = length.min(width - 330.0);
            let dot = Rect::new(20.0, y + 12.0, 8.0, 8.0);
            self.push(Pane::Header, None, dot, Kind::Dot(ink), false);
            let rect = Rect::new(36.0, y, length + 4.0, 32.0);
            self.text(Pane::Header, rect, notice, Style::Body, Ink::Text);
            let mut left = rect.right() + 14.0;
            for (label, id) in self.update_buttons() {
                let (length, _) = self.measure(label, Style::Center, 1000.0);
                let rect = Rect::new(left, y, length + 28.0, 32.0);
                let kind = Kind::Button(label.to_string());
                self.push(Pane::Header, Some(id), rect, kind, false);
                left = rect.right() + 8.0;
            }
            y += 44.0;
        }
        y
    }

    fn layout_side(&mut self, scroll: f32) -> f32 {
        let mut y = self.side.y + 6.0 - scroll;
        for page in Page::listed() {
            let section = match page {
                Page::Event(0) => Some(lang::text().events_section),
                Page::Layer(0) => Some(lang::text().layers_section),
                _ => None,
            };
            if let Some(section) = section {
                if page != Page::Event(0) {
                    let line = Rect::new(20.0, y + 10.0, SIDE - 40.0, 1.0);
                    self.push(Pane::Side, None, line, Kind::Divider, false);
                    y += 21.0;
                }
                let rect = Rect::new(20.0, y, SIDE - 40.0, 24.0);
                self.text(Pane::Side, rect, section, Style::Section, Ink::Muted);
                y += 32.0;
            }
            let rect = Rect::new(8.0, y, SIDE - 16.0, 30.0);
            let nav = Kind::Nav(page.title(), self.page == page);
            self.push(Pane::Side, Some(Id::Nav(page)), rect, nav, false);
            if let Some(on) = self.enabled(page).map(|on| *on) {
                let toggle = Rect::new(
                    rect.right() - 12.0 - TOGGLE.0,
                    rect.middle() - TOGGLE.1 / 2.0,
                    TOGGLE.0,
                    TOGGLE.1,
                );
                let id = Some(Id::Enable(page));
                self.push(Pane::Side, id, toggle, Kind::Toggle(on), false);
            }
            y += 32.0;
        }
        y + 10.0
    }

    fn layout_main(&mut self, scroll: f32) -> f32 {
        let text = lang::text();
        let page = self.page;
        let w = (self.main.w - PAD * 2.0).min(COLUMN);
        let x = self.main.x + PAD;
        let mut y = self.main.y + 8.0 - scroll;
        let title = Rect::new(x, y, w - TOGGLE.0 - 16.0, 36.0);
        let program = PROGRAM.contains(&page);
        let heading = if program { text.settings } else { page.title() };
        self.text(Pane::Main, title, heading, Style::Title, Ink::Text);
        let mut dims = false;
        if let Some(on) = self.enabled(page).map(|on| *on) {
            let rect = Rect::new(x + w - TOGGLE.0, y + 8.0, TOGGLE.0, TOGGLE.1);
            self.push(
                Pane::Main,
                Some(Id::Enable(page)),
                rect,
                Kind::Toggle(on),
                false,
            );
            dims = true;
        }
        y += 36.0;
        if program {
            let mut left = x;
            for tab in PROGRAM {
                let (length, _) = self.measure(tab.title(), Style::Body, 1000.0);
                let rect = Rect::new(left, y, length + 2.0, 32.0);
                let kind = Kind::Tab(tab.title(), tab == page);
                self.push(Pane::Main, Some(Id::Nav(tab)), rect, kind, false);
                left += length + 26.0;
            }
            y += 46.0;
        } else {
            let hint = Rect::new(x, y, w, 18.0);
            self.text(Pane::Main, hint, page.hint(), Style::Caption, Ink::Muted);
            y += 38.0;
        }
        match page {
            Page::Event(_) => {
                y = self.panel(x, y, w, |this, y| {
                    let y = this.select(text.pattern, Id::Pattern, x, y, w, dims);
                    this.slider(text.strength, Id::Gain, x, y, w, dims)
                });
                y = self.layout_trigger(x, y, w, dims);
                y = self.button(text.test, Id::Test, x, y);
            }
            Page::Layer(index) => {
                y = self.panel(x, y, w, |this, y| {
                    let y = this.slider(text.strength, Id::Gain, x, y, w, dims);
                    this.slider(text.frequency, Id::Freq, x, y, w, dims)
                });
                if LAYERS[index].trigger {
                    y = self.layout_trigger(x, y, w, dims);
                }
                y = self.button(text.hold_to_test, Id::Test, x, y);
            }
            Page::General => y = self.layout_general(x, y, w),
            Page::Status => y = self.layout_status(x, y, w),
        }
        y + 20.0
    }

    fn button(&mut self, text: &str, id: Id, x: f32, y: f32) -> f32 {
        let (length, _) = self.measure(text, Style::Center, 1000.0);
        let rect = Rect::new(x, y, length + 36.0, 34.0);
        self.push(
            Pane::Main,
            Some(id),
            rect,
            Kind::Button(text.to_string()),
            false,
        );
        y + 34.0
    }

    fn layout_trigger(&mut self, x: f32, y: f32, w: f32, dims: bool) -> f32 {
        let text = lang::text();
        let active = self.trigger().is_some_and(|trigger| trigger.is_some());
        self.panel(x, y, w, |this, y| {
            let mut y = this.select(text.trigger, Id::TriggerMode, x, y, w, dims);
            if active {
                y = this.slider(text.trigger_strength, Id::TriggerForce, x, y, w, dims);
                y = this.select(text.trigger_side, Id::TriggerSide, x, y, w, dims);
            }
            y
        })
    }

    fn layout_general(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let text = lang::text();
        let y = self.panel(x, y, w, |this, y| {
            let y = this.slider(text.master, Id::Master, x, y, w, false);
            let y = this.slider(text.scorer, Id::Scorer, x, y, w, false);
            let y = this.slider(text.weak_hits.0, Id::WeakHits, x, y, w, false);
            let hint = text.weak_hits.1;
            let rect = Rect::new(x + INSET, y - 11.0, w - INSET * 2.0, 16.0);
            this.text(Pane::Main, rect, hint, Style::Caption, Ink::Muted);
            y + 11.0
        });
        let y = self.panel(x, y, w, |this, y| {
            let y = this.switch(text.team_color.0, text.team_color.1, Id::TeamColor, x, y, w);
            let y = this.divider(x, y, w);
            let y = this.select(text.jump_button, Id::JumpButton, x, y, w, false);
            let y = this.divider(x, y, w);
            this.switch(text.autostart.0, text.autostart.1, Id::Autostart, x, y, w)
        });
        let transparency = if !self.backdrop {
            text.transparency_unsupported
        } else if personalize("EnableTransparency") == Some(0) {
            text.transparency_off
        } else {
            text.transparency.1
        };
        let y = self.panel(x, y, w, |this, y| {
            let y = this.select(text.language, Id::Language, x, y, w, false);
            let y = this.divider(x, y, w);
            let y = this.switch(text.transparency.0, transparency, Id::Transparency, x, y, w);
            let y = this.divider(x, y, w);
            this.switch(text.accent.0, text.accent.1, Id::SystemAccent, x, y, w)
        });
        let y = self.panel(x, y, w, |this, y| {
            let y = this.switch(text.updates.0, text.updates.1, Id::Updates, x, y, w);
            let y = this.divider(x, y, w);
            this.layout_update(x, y, w)
        });
        let y = self.button(text.reset, Id::Reset, x, y) + 18.0;
        let about = format!(
            "{}: {}\n{TITLE} {} · © 2026 Crosbic · GNU GPL v3",
            text.config_file,
            self.context.config_path.display(),
            env!("CARGO_PKG_VERSION"),
        );
        let (_, height) = self.measure(&about, Style::Note, w);
        let rect = Rect::new(x, y, w, height + 2.0);
        self.text(Pane::Main, rect, about, Style::Note, Ink::Muted);
        y + height
    }

    fn update_state(&self) -> (String, Ink) {
        let text = lang::text();
        match &self.stage {
            Stage::Unknown => (text.update_unknown.to_string(), Ink::Muted),
            Stage::Checking => (text.update_checking.to_string(), Ink::Muted),
            Stage::Latest => (text.update_latest.to_string(), Ink::Muted),
            Stage::Available(release) => ((text.update_available)(&release.version), Ink::Green),
            Stage::Loading(_, percent) => ((text.update_loading)(*percent), Ink::Muted),
            Stage::Ready => (text.update_ready.to_string(), Ink::Muted),
            Stage::Failed(_, Problem::Network(_)) => (text.update_network.to_string(), Ink::Red),
            Stage::Failed(_, Problem::Damaged) => (text.update_damaged.to_string(), Ink::Red),
            Stage::Failed(_, Problem::Write(error)) => ((text.update_write)(error), Ink::Red),
        }
    }

    fn update_buttons(&self) -> Vec<(&'static str, Id)> {
        let text = lang::text();
        if self.stage.busy() {
            Vec::new()
        } else if self.stage.release().is_some() {
            vec![(text.install, Id::Update), (text.whats_new, Id::News)]
        } else {
            vec![(text.check_now, Id::Update)]
        }
    }

    fn layout_update(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let text = lang::text();
        let (state, ink) = self.update_state();
        let mut right = x + w - INSET;
        for (label, id) in self.update_buttons() {
            let (length, _) = self.measure(label, Style::Center, 1000.0);
            let rect = Rect::new(right - length - 28.0, y + 12.0, length + 28.0, 32.0);
            let kind = Kind::Button(label.to_string());
            self.push(Pane::Main, Some(id), rect, kind, false);
            right = rect.x - 8.0;
        }
        let width = right - x - INSET;
        let version = format!("{} {}", text.version, env!("CARGO_PKG_VERSION"));
        let title_rect = Rect::new(x + INSET, y + 8.0, width, 20.0);
        let state_rect = Rect::new(x + INSET, y + 29.0, width, 16.0);
        self.text(Pane::Main, title_rect, version, Style::Body, Ink::Text);
        self.text(Pane::Main, state_rect, state, Style::Caption, ink);
        y + 56.0
    }

    fn layout_status(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let text = lang::text();
        let status = self.status.clone();
        let audio = status
            .audio
            .or(status.audio_error.map(|error| text.message(&error)))
            .unwrap_or_else(|| text.waiting.to_string());
        let rows = [
            (
                text.game,
                if status.link {
                    text.connected
                } else {
                    text.not_running
                }
                .to_string(),
            ),
            (
                text.player,
                status.player.unwrap_or_else(|| "—".to_string()),
            ),
            (text.haptics, audio),
            (
                text.triggers,
                if status.hid {
                    text.working
                } else {
                    text.waiting
                }
                .to_string(),
            ),
        ];
        let y = self.panel(x, y, w, |this, mut y| {
            for (label, value) in rows {
                let rect = Rect::new(x + INSET, y, LABEL, 30.0);
                this.text(Pane::Main, rect, label, Style::Body, Ink::Muted);
                let left = x + INSET + LABEL;
                let rect = Rect::new(left, y, w - LABEL - INSET * 2.0, 30.0);
                this.text(Pane::Main, rect, value, Style::Body, Ink::Text);
                y += 30.0;
            }
            y
        });
        let heading = Rect::new(x, y, w, 28.0);
        self.text(Pane::Main, heading, text.log, Style::Strong, Ink::Text);
        self.panel(x, y + 34.0, w, |this, mut y| {
            if status.log.is_empty() {
                let rect = Rect::new(x + INSET, y, w - INSET * 2.0, 26.0);
                this.text(Pane::Main, rect, text.log_empty, Style::Body, Ink::Muted);
                return y + 26.0;
            }
            for line in status.log.iter().rev() {
                let rect = Rect::new(x + INSET, y, 76.0, 24.0);
                this.text(
                    Pane::Main,
                    rect,
                    local_time(line.at),
                    Style::Body,
                    Ink::Muted,
                );
                let rect = Rect::new(x + INSET + 76.0, y, w - INSET * 2.0 - 76.0, 24.0);
                this.text(Pane::Main, rect, log_text(line), Style::Body, Ink::Text);
                y += 24.0;
            }
            y
        })
    }

    fn paint(&mut self) {
        let passed = self.elapsed();
        let scrolling = self.glide_scroll(passed);
        self.layout();
        let moving = self.glide_toggles(passed) || scrolling;
        let window = self.window;
        let (scale, palette) = (self.scale, self.palette);
        let Some(mut painter) = self.painter.take() else {
            return;
        };
        let background = (!self.glass).then_some(palette.background);
        let result = painter.paint(window, scale, background, |canvas| self.draw(canvas));
        self.painter = Some(painter);
        if let Err(error) = result {
            println!("settings: {error}");
        }
        if moving {
            let _ = unsafe { DwmFlush() };
            self.invalidate();
        } else {
            self.frame = None;
        }
    }

    fn draw(&self, canvas: &Canvas) {
        let palette = self.palette;
        let header = Rect::new(0.0, 0.0, self.main.right(), self.side.y);
        for (pane, rect) in [
            (Pane::Header, header),
            (Pane::Side, self.side),
            (Pane::Main, self.main),
        ] {
            canvas.clip(rect, || {
                for item in self.items.iter().filter(|item| item.pane == pane) {
                    self.draw_item(canvas, item);
                }
            });
        }
        for (rect, height, scroll) in [
            (self.side, self.heights.0, self.scroll.0),
            (self.main, self.heights.1, self.scroll.1),
        ] {
            if height > rect.h + 1.0 {
                let length = (rect.h * rect.h / height).max(24.0);
                let y = rect.y + (rect.h - length) * scroll / (height - rect.h);
                let bar = Rect::new(rect.right() - 7.0, y + 2.0, 4.0, length - 4.0);
                canvas.fill(bar, 2.0, palette.off, 1.0);
            }
        }
    }

    fn ink(&self, ink: Ink) -> u32 {
        match ink {
            Ink::Text => self.palette.text,
            Ink::Muted => self.palette.muted,
            Ink::Off => self.palette.off,
            Ink::Green => self.palette.green,
            Ink::Orange => self.palette.orange,
            Ink::Red => self.palette.red,
        }
    }

    fn draw_item(&self, canvas: &Canvas, item: &Item) {
        let palette = self.palette;
        let rect = item.rect;
        let alpha = if item.dims {
            0.45 + 0.55 * self.toggled(Some(Id::Enable(self.page)))
        } else {
            1.0
        };
        let hovered = item.id.is_some() && item.id == self.hover;
        let pressed = item.id.is_some() && item.id == self.pressed;
        let mut ring = (rect.grow(2.0), 6.0);
        match &item.kind {
            Kind::Text(text, style, ink) => {
                canvas.text(text, *style, rect, self.ink(*ink), alpha);
            }
            Kind::Panel => {
                canvas.fill(rect, 6.0, palette.panel, 1.0);
                canvas.outline(rect, 6.0, 1.0, palette.edge, 1.0);
            }
            Kind::Divider => canvas.fill(rect, 0.0, palette.line, 1.0),
            Kind::Dot(ink) => {
                canvas.circle(rect.x + 4.0, rect.middle(), 4.0, self.ink(*ink), 1.0);
            }
            Kind::Nav(title, selected) => {
                if *selected || hovered {
                    canvas.fill(rect, 4.0, palette.subtle, 1.0);
                }
                if *selected {
                    let mark = Rect::new(rect.x, rect.middle() - 8.0, 3.0, 16.0);
                    canvas.fill(mark, 1.5, palette.accent, 1.0);
                }
                let text = Rect::new(rect.x + 12.0, rect.y, rect.w - 68.0, rect.h);
                canvas.text(title, Style::Body, text, palette.text, 1.0);
                ring = (rect, 4.0);
            }
            Kind::Tab(title, selected) => {
                let ink = if *selected || hovered {
                    palette.text
                } else {
                    palette.muted
                };
                canvas.text(title, Style::Body, rect, ink, 1.0);
                if *selected {
                    let middle = rect.x + rect.w / 2.0;
                    let mark = Rect::new(middle - 8.0, rect.bottom() - 3.0, 16.0, 3.0);
                    canvas.fill(mark, 1.5, palette.accent, 1.0);
                }
                ring = (Rect::new(rect.x - 6.0, rect.y, rect.w + 12.0, rect.h), 4.0);
            }
            Kind::Gear(selected) => {
                if *selected || hovered {
                    canvas.fill(rect, 4.0, palette.subtle, 1.0);
                }
                canvas.text(GEAR, Style::Icon, rect, palette.text, 1.0);
                ring = (rect, 4.0);
            }
            Kind::Toggle(_) => {
                let round = rect.h / 2.0;
                let on = self.toggled(item.id);
                let shade = if hovered { 0.9 } else { 1.0 };
                canvas.fill(rect, round, palette.subtle, 1.0 - on);
                canvas.outline(rect, round, 1.0, palette.off, 1.0 - on);
                canvas.fill(rect, round, palette.accent, on * shade);
                let x = rect.x + round + (rect.w - rect.h) * on;
                let knob = mix(palette.muted, palette.on_accent, on);
                canvas.circle(x, rect.middle(), if hovered { 7.0 } else { 6.0 }, knob, 1.0);
                ring = (rect.grow(3.0), rect.h / 2.0 + 3.0);
            }
            Kind::Slider { fraction, orange } => {
                let accent = if *orange {
                    palette.orange
                } else {
                    palette.accent
                };
                let (left, length) = (rect.x + 8.0, rect.w - 16.0);
                let x = left + length * fraction;
                let track = Rect::new(left, rect.middle() - 2.0, length, 4.0);
                canvas.fill(track, 2.0, palette.off, alpha);
                canvas.fill(Rect::new(left, track.y, x - left, 4.0), 2.0, accent, alpha);
                let radius = match (pressed, hovered) {
                    (true, _) => 5.0,
                    (false, true) => 7.0,
                    _ => 6.0,
                };
                canvas.circle(x, rect.middle(), 10.0, palette.line, 1.0);
                canvas.circle(x, rect.middle(), 9.0, palette.thumb, 1.0);
                canvas.circle(x, rect.middle(), radius, accent, alpha);
                ring = (Rect::new(rect.x, rect.y + 8.0, rect.w, rect.h - 16.0), 8.0);
            }
            Kind::Select(text) => {
                let fill = if hovered {
                    palette.hover
                } else {
                    palette.control
                };
                canvas.fill(rect, 4.0, fill, alpha);
                canvas.outline(rect, 4.0, 1.0, palette.line, alpha);
                let inner = Rect::new(rect.x + 12.0, rect.y, rect.w - 40.0, rect.h);
                canvas.text(text, Style::Body, inner, palette.text, alpha);
                let (x, y) = (rect.right() - 18.0, rect.middle());
                let tip = (x, y + 2.0);
                canvas.line((x - 4.0, y - 2.0), tip, 1.5, palette.muted, alpha);
                canvas.line((x + 4.0, y - 2.0), tip, 1.5, palette.muted, alpha);
            }
            Kind::Button(text) => {
                let held = pressed || (item.id == Some(Id::Test) && self.holding.is_some());
                let (fill, text_color) = if held {
                    (palette.accent, palette.on_accent)
                } else if hovered {
                    (palette.hover, palette.text)
                } else {
                    (palette.control, palette.text)
                };
                canvas.fill(rect, 4.0, fill, 1.0);
                canvas.outline(rect, 4.0, 1.0, palette.line, 1.0);
                canvas.text(text, Style::Center, rect, text_color, 1.0);
            }
        }
        if self.keyboard && item.id == self.focus && self.focusable(item) {
            canvas.outline(ring.0, ring.1, 2.0, palette.accent, 1.0);
        }
    }

    fn focusable(&self, item: &Item) -> bool {
        match item.id {
            None => false,
            Some(Id::Nav(page)) => item.pane != Pane::Side || page == self.listed,
            Some(_) => item.pane != Pane::Side,
        }
    }

    fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let x = (lparam.0 & 0xFFFF) as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
        (x / self.scale, y / self.scale)
    }

    fn hit(&self, (x, y): (f32, f32)) -> Option<Id> {
        self.items
            .iter()
            .rev()
            .filter(|item| match item.pane {
                Pane::Header => y < self.side.y,
                Pane::Side => self.side.contains(x, y),
                Pane::Main => self.main.contains(x, y),
            })
            .find(|item| {
                let reach = if matches!(item.kind, Kind::Toggle(_)) {
                    6.0
                } else {
                    0.0
                };
                item.id.is_some() && item.rect.grow(reach).contains(x, y)
            })
            .and_then(|item| item.id)
    }

    fn slide(&mut self, id: Id, x: f32) {
        let Some(rect) = self
            .items
            .iter()
            .find(|item| item.id == Some(id))
            .map(|item| item.rect)
        else {
            return;
        };
        if let Some(range) = self.range(id) {
            let fraction = ((x - rect.x - 8.0) / (rect.w - 16.0)).clamp(0.0, 1.0);
            self.set_value(id, range.min + fraction * (range.max - range.min));
        }
    }

    fn mouse_move(&mut self, lparam: LPARAM) {
        if !self.tracking {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.window,
                dwHoverTime: 0,
            };
            self.tracking = unsafe { TrackMouseEvent(&mut track) }.is_ok();
        }
        let point = self.point(lparam);
        if let Some(id) = self.pressed
            && Range::of(id).is_some()
        {
            self.slide(id, point.0);
            return;
        }
        let hover = self.hit(point);
        if hover != self.hover {
            self.hover = hover;
            self.invalidate();
        }
        if self.pressed == Some(Id::Test) && hover != Some(Id::Test) {
            self.release();
        }
    }

    fn mouse_down(&mut self, lparam: LPARAM) {
        let point = self.point(lparam);
        self.keyboard = false;
        let Some(id) = self.hit(point) else {
            self.invalidate();
            return;
        };
        self.pressed = Some(id);
        self.focus = Some(id);
        unsafe { SetCapture(self.window) };
        if Range::of(id).is_some() {
            self.slide(id, point.0);
        } else if id == Id::Test && matches!(self.page, Page::Layer(_)) {
            self.press_test();
        }
        self.invalidate();
    }

    fn mouse_up(&mut self, lparam: LPARAM) -> After {
        self.release();
        let Some(id) = self.pressed.take() else {
            return After::Nothing;
        };
        let _ = unsafe { ReleaseCapture() };
        self.invalidate();
        if self.hit(self.point(lparam)) == Some(id) {
            self.activate(id)
        } else {
            After::Nothing
        }
    }

    fn cancel(&mut self) {
        self.release();
        if self.pressed.take().is_some() {
            self.invalidate();
        }
    }

    fn wheel(&mut self, delta: i16, x: i32, y: i32) {
        let mut point = POINT { x, y };
        let _ = unsafe { ScreenToClient(self.window, &mut point) };
        let step = -f32::from(delta) / 120.0 * 66.0;
        if (point.x as f32) < SIDE * self.scale {
            self.goal.0 += step;
        } else {
            self.goal.1 += step;
        }
        self.limit_scroll();
        self.hover = None;
        self.invalidate();
    }

    fn reveal(&mut self) {
        self.layout();
        let found = self
            .items
            .iter()
            .find(|item| item.id == self.focus && self.focusable(item))
            .map(|item| (item.pane, item.rect.grow(10.0)));
        let Some((pane, rect)) = found else { return };
        let (view, scroll, goal) = match pane {
            Pane::Header => return,
            Pane::Side => (self.side, self.scroll.0, &mut self.goal.0),
            Pane::Main => (self.main, self.scroll.1, &mut self.goal.1),
        };
        if rect.y < view.y {
            *goal = scroll - (view.y - rect.y);
        } else if rect.bottom() > view.bottom() {
            *goal = scroll + rect.bottom() - view.bottom();
        }
        self.limit_scroll();
    }

    fn key_down(&mut self, key: u16, repeated: bool) -> After {
        self.keyboard = true;
        self.invalidate();
        let mut after = After::Nothing;
        if key == VK_TAB.0 {
            let ids: Vec<Id> = self
                .items
                .iter()
                .filter(|item| self.focusable(item))
                .filter_map(|item| item.id)
                .collect();
            if ids.is_empty() {
                return after;
            }
            let back = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
            let current = ids.iter().position(|id| Some(*id) == self.focus);
            let next = match (current, back) {
                (None, false) => 0,
                (None, true) => ids.len() - 1,
                (Some(index), false) => (index + 1) % ids.len(),
                (Some(index), true) => (index + ids.len() - 1) % ids.len(),
            };
            self.focus = Some(ids[next]);
        } else if key == VK_SPACE.0 || key == VK_RETURN.0 {
            if repeated {
                return after;
            }
            match self.focus {
                Some(Id::Test) => self.press_test(),
                Some(id) => after = self.activate(id),
                None => {}
            }
        } else if key == VK_UP.0 || key == VK_DOWN.0 {
            if matches!(self.focus, None | Some(Id::Nav(_))) {
                let current = match self.focus {
                    Some(Id::Nav(page)) => page,
                    _ => self.page,
                };
                let pages = if PROGRAM.contains(&current) {
                    PROGRAM.to_vec()
                } else {
                    Page::listed()
                };
                let index = pages.iter().position(|page| *page == current).unwrap_or(0);
                let next = if key == VK_UP.0 {
                    index.saturating_sub(1)
                } else {
                    (index + 1).min(pages.len() - 1)
                };
                self.go(pages[next]);
            }
        } else if (key == VK_LEFT.0 || key == VK_RIGHT.0)
            && let Some(id) = self.focus
            && let Some(range) = self.range(id)
        {
            let step = if key == VK_LEFT.0 {
                -range.step
            } else {
                range.step
            };
            let value = self.value(id) + step;
            self.set_value(id, value);
        }
        self.reveal();
        after
    }

    fn anchor(&self, id: Id) -> POINT {
        let rect = self
            .items
            .iter()
            .find(|item| item.id == Some(id))
            .map(|item| item.rect)
            .unwrap_or_default();
        let mut point = POINT {
            x: (rect.x * self.scale) as i32,
            y: ((rect.bottom() + 2.0) * self.scale) as i32,
        };
        let _ = unsafe { ClientToScreen(self.window, &mut point) };
        point
    }
}

fn finish(window: HWND, after: Option<After>) {
    match after {
        Some(After::Menu(id)) => {
            let Some(((options, current), point)) =
                with(|settings| (settings.options(id), settings.anchor(id)))
            else {
                return;
            };
            let chosen = unsafe {
                let Ok(menu) = CreatePopupMenu() else { return };
                for (index, title) in options.iter().enumerate() {
                    let _ = AppendMenuW(menu, MF_STRING, index + 1, &HSTRING::from(title));
                }
                let _ = CheckMenuRadioItem(
                    menu,
                    1,
                    options.len() as u32,
                    current as u32 + 1,
                    MF_BYCOMMAND.0,
                );
                let chosen = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY,
                    point.x,
                    point.y,
                    None,
                    window,
                    None,
                );
                let _ = DestroyMenu(menu);
                chosen.0 as usize
            };
            if chosen > 0 && chosen - 1 != current {
                with(|settings| settings.choose(id, chosen - 1));
            }
        }
        Some(After::Reset) => {
            let answer = unsafe {
                MessageBoxW(
                    Some(window),
                    &HSTRING::from(lang::text().reset_question),
                    &HSTRING::from(TITLE),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                )
            };
            if answer == IDYES {
                with(Settings::reset);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            unsafe { BeginPaint(window, &mut paint) };
            with(Settings::paint);
            let _ = unsafe { EndPaint(window, &paint) };
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            with(|settings| settings.invalidate());
        }
        WM_TIMER if wparam.0 == TICK_TIMER => {
            with(Settings::tick);
        }
        WM_TIMER if wparam.0 == SAVE_TIMER => {
            with(Settings::save);
        }
        WM_MOUSEMOVE => {
            with(|settings| settings.mouse_move(lparam));
        }
        WM_MOUSELEAVE => {
            with(|settings| {
                settings.tracking = false;
                settings.hover = None;
                settings.invalidate();
            });
        }
        WM_LBUTTONDOWN => {
            with(|settings| settings.mouse_down(lparam));
        }
        WM_LBUTTONUP => {
            let after = with(|settings| settings.mouse_up(lparam));
            finish(window, after);
        }
        WM_CAPTURECHANGED | WM_KILLFOCUS => {
            with(Settings::cancel);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let x = i32::from((lparam.0 & 0xFFFF) as i16);
            let y = i32::from(((lparam.0 >> 16) & 0xFFFF) as i16);
            with(|settings| settings.wheel(delta, x, y));
        }
        WM_KEYDOWN => {
            let repeated = lparam.0 & (1 << 30) != 0;
            let after = with(|settings| settings.key_down(wparam.0 as u16, repeated));
            finish(window, after);
        }
        WM_KEYUP => {
            with(Settings::release);
        }
        WM_GETMINMAXINFO => {
            let scale = unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0;
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            info.ptMinTrackSize = POINT {
                x: (MIN_SIZE.0 * scale).round() as i32,
                y: (MIN_SIZE.1 * scale).round() as i32,
            };
        }
        WM_DPICHANGED => {
            let scale = (wparam.0 & 0xFFFF) as f32 / 96.0;
            with(|settings| settings.scale = scale);
            let area = unsafe { *(lparam.0 as *const RECT) };
            let _ = unsafe {
                SetWindowPos(
                    window,
                    None,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            with(|settings| settings.invalidate());
        }
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            with(Settings::restyle);
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        }
        WM_CLOSE => close(),
        WM_DESTROY => {}
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_snap_to_clean_steps() {
        let range = Range::of(Id::Gain).unwrap();
        assert_eq!(range.snap(0.349), 0.35);
        assert_eq!(range.snap(9.0), 2.0);
        assert_eq!(range.snap(-1.0), 0.0);
        assert_eq!(Range::of(Id::Freq).unwrap().snap(61.0), 60.0);
    }

    #[test]
    fn every_event_has_its_own_effect() {
        let mut effects = Effects::default();
        for (index, event) in EVENTS.iter().enumerate() {
            (event.get)(&mut effects).cooldown_ms = 9000 + index as u64;
        }
        for (index, event) in EVENTS.iter().enumerate() {
            assert_eq!((event.get)(&mut effects).cooldown_ms, 9000 + index as u64);
        }
    }

    #[test]
    fn log_lines_are_translated() {
        let line = |text: &str| LogLine {
            at: 0,
            text: text.to_string(),
        };
        let hit = lang::text().events[0].0;
        assert_eq!(log_text(&line("hit x0.70")), format!("{hit} · 70%"));
        assert_eq!(log_text(&line("something new")), "something new");
    }
}
