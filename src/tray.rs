use std::{cell::RefCell, path::PathBuf, sync::mpsc::Sender};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{CreateBitmap, DeleteObject},
        System::LibraryLoader::{
            GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        },
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_RESPECT_QUIET_TIME,
                NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK,
                NIN_SELECT, NINF_KEY, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AllowSetForegroundWindow, AppendMenuW, CreateIconIndirect, CreatePopupMenu,
                CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow,
                DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, GetWindowThreadProcessId,
                HICON, ICONINFO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
                PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
                SetForegroundWindow, SetTimer, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
                WM_CONTEXTMENU, WM_DESTROY, WM_ENDSESSION, WM_NULL, WM_TIMER, WNDCLASSW,
            },
        },
    },
    core::{HSTRING, PCSTR, PCWSTR, Result, w},
};

use crate::{
    autostart,
    engine::{Input, SharedStatus},
    lang, settings,
    update::{Stage, Updater},
};

pub const TITLE: &str = "Sense League";
const CLASS: PCWSTR = w!("SenseLeagueTray");
const WM_TRAY: u32 = WM_APP + 1;
const WM_SHOW: u32 = WM_APP + 2;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
const ICON_ID: u32 = 1;
const MOOD_TIMER: usize = 1;
const SET_PREFERRED_APP_MODE: usize = 135;
const ALLOW_DARK: i32 = 1;
const COMMAND_SETTINGS: usize = 1;
const COMMAND_AUTOSTART: usize = 2;
const COMMAND_QUIT: usize = 3;
const COMMAND_UPDATE: usize = 4;
const BLUE: [u8; 3] = [0x18, 0x73, 0xFF];
const ORANGE: [u8; 3] = [0xE0, 0x6A, 0x18];
const GREY: [u8; 3] = [0x6B, 0x72, 0x80];

#[derive(Clone)]
pub struct Context {
    pub config_path: PathBuf,
    pub inputs: Sender<Input>,
    pub status: SharedStatus,
    pub updater: Updater,
}

#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Sleeping,
    Testing,
    Playing,
    Trouble,
}

impl Mood {
    fn read(status: &SharedStatus) -> Self {
        let Ok(status) = status.lock() else {
            return Self::Sleeping;
        };
        match (status.link, status.audio.is_some(), settings::is_open()) {
            (true, true, _) => Self::Playing,
            (true, false, _) => Self::Trouble,
            (false, _, true) => Self::Testing,
            _ => Self::Sleeping,
        }
    }

    fn color(self) -> [u8; 3] {
        match self {
            Self::Playing | Self::Testing => BLUE,
            Self::Trouble => ORANGE,
            Self::Sleeping => GREY,
        }
    }

    fn tooltip(self) -> String {
        let text = lang::text();
        let state = match self {
            Self::Playing => text.playing,
            Self::Trouble => text.trouble,
            Self::Testing => text.testing,
            Self::Sleeping => text.sleeping,
        };
        format!("{TITLE}: {state}")
    }
}

const SAMPLES: usize = 6;
const ICON_SPAN: f32 = 276.0;
const PAD_LIFT: f32 = 12.0;
const PAD_EDGE: [(f32, f32); 16] = [
    (0.0, -45.0),
    (40.0, -45.0),
    (55.6, -50.9),
    (73.8, -50.1),
    (88.0, -42.0),
    (101.4, -13.4),
    (111.3, 24.1),
    (114.0, 58.0),
    (109.2, 72.2),
    (99.8, 78.8),
    (88.4, 77.4),
    (78.0, 68.0),
    (69.0, 53.9),
    (60.4, 42.7),
    (50.0, 36.0),
    (0.0, 36.0),
];

struct Tray {
    window: HWND,
    context: Context,
    taskbar_created: u32,
    tooltip: String,
    announced: Option<String>,
    icon: HICON,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

fn on_pad(x: f32, y: f32) -> bool {
    let x = x.abs();
    if (x - 40.0).hypot(y - 10.0) < 17.0 {
        return false;
    }
    let mut inside = false;
    let mut last = PAD_EDGE[PAD_EDGE.len() - 1];
    for point in PAD_EDGE {
        if (point.1 > y) != (last.1 > y) {
            let slope = (last.0 - point.0) / (last.1 - point.1);
            inside ^= x < point.0 + slope * (y - point.1);
        }
        last = point;
    }
    inside
}

fn icon_pixels(color: [u8; 3], size: usize) -> Vec<u8> {
    let step = ICON_SPAN / size as f32;
    let center = (size as f32 - 1.0) / 2.0;
    let mut pixels = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let distance = (x as f32 - center).hypot(y as f32 - center);
            let disc = (size as f32 * 0.485 + 0.5 - distance).clamp(0.0, 1.0);
            let covered = (0..SAMPLES * SAMPLES)
                .filter(|sample| {
                    let part = |index: usize| (index as f32 + 0.5) / SAMPLES as f32 - 0.5;
                    let left = (x as f32 - center + part(sample % SAMPLES)) * step;
                    let top = (y as f32 - center + part(sample / SAMPLES)) * step;
                    on_pad(left, top + PAD_LIFT)
                })
                .count();
            let white = covered as f32 / (SAMPLES * SAMPLES) as f32;
            let offset = (y * size + x) * 4;
            for (channel, value) in color.iter().rev().enumerate() {
                let mixed = f32::from(*value) * (1.0 - white) + 255.0 * white;
                pixels[offset + channel] = mixed.round() as u8;
            }
            pixels[offset + 3] = (disc * 255.0).round() as u8;
        }
    }
    pixels
}

fn make_icon(color: [u8; 3], size: i32) -> Result<HICON> {
    let pixels = icon_pixels(color, size as usize);
    let mask = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
    unsafe {
        let info = ICONINFO {
            fIcon: true.into(),
            hbmColor: CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast())),
            hbmMask: CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast())),
            ..Default::default()
        };
        let icon = CreateIconIndirect(&info);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        icon
    }
}

pub fn show_running() -> bool {
    unsafe {
        let Ok(window) = FindWindowW(CLASS, None) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        PostMessageW(Some(window), WM_SHOW, WPARAM(0), LPARAM(0)).is_ok()
    }
}

fn follow_system_theme() {
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        if let Some(function) = GetProcAddress(library, PCSTR(SET_PREFERRED_APP_MODE as _)) {
            let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(function);
            set_mode(ALLOW_DARK);
        }
    }
}

pub fn run(context: Context, show: bool) -> Result<()> {
    follow_system_theme();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &HSTRING::from(TITLE),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let mood = Mood::read(&context.status);
        TRAY.set(Some(Tray {
            window,
            context: context.clone(),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            tooltip: mood.tooltip(),
            announced: None,
            icon: tray_icon(window, mood),
        }));
        let added = notify(window, NIM_ADD);
        SetTimer(Some(window), MOOD_TIMER, 1000, None);
        if show || !added {
            settings::show(&context);
        }

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn tray_icon(window: HWND, mood: Mood) -> HICON {
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(window)) };
    make_icon(mood.color(), size.max(16)).unwrap_or_default()
}

fn notify(window: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    TRAY.with_borrow(|tray| {
        let Some(tray) = tray else { return false };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            hIcon: tray.icon,
            ..Default::default()
        };
        write_text(&mut data.szTip, &tray.tooltip);
        let done = unsafe { Shell_NotifyIconW(action, &data) }.as_bool();
        if action == NIM_ADD {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
        }
        done
    })
}

fn context() -> Option<Context> {
    TRAY.with_borrow(|tray| tray.as_ref().map(|tray| tray.context.clone()))
}

pub fn refresh() {
    let changed = TRAY.with_borrow_mut(|tray| {
        let tray = tray.as_mut()?;
        let mood = Mood::read(&tray.context.status);
        let tooltip = mood.tooltip();
        if tooltip == tray.tooltip {
            return None;
        }
        tray.tooltip = tooltip;
        let icon = tray_icon(tray.window, mood);
        Some((tray.window, std::mem::replace(&mut tray.icon, icon)))
    });
    if let Some((window, old)) = changed {
        notify(window, NIM_MODIFY);
        let _ = unsafe { DestroyIcon(old) };
    }
}

fn follow_update(window: HWND) {
    let Some(context) = context() else { return };
    match context.updater.stage() {
        Stage::Ready => {
            context.updater.reopen_window(settings::is_open());
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        Stage::Available(release) => {
            let playing = context.status.lock().is_ok_and(|status| status.link);
            let known = TRAY.with_borrow(|tray| {
                tray.as_ref()
                    .is_none_or(|tray| tray.announced.as_ref() == Some(&release.version))
            });
            if known || playing {
                return;
            }
            TRAY.with_borrow_mut(|tray| {
                if let Some(tray) = tray {
                    tray.announced = Some(release.version.clone());
                }
            });
            if !settings::is_open() {
                announce(window, &release.version);
            }
        }
        _ => {}
    }
}

fn announce(window: HWND, version: &str) {
    let text = lang::text();
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON_ID,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_USER | NIIF_RESPECT_QUIET_TIME,
        ..Default::default()
    };
    write_text(&mut data.szInfoTitle, &(text.update_available)(version));
    write_text(&mut data.szInfo, text.update_notice);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn write_text(target: &mut [u16], text: &str) {
    let text: Vec<u16> = text.encode_utf16().take(target.len() - 1).collect();
    target[..text.len()].copy_from_slice(&text);
}

fn show_menu(window: HWND) {
    let Some(context) = context() else { return };
    let text = lang::text();
    let autostart = autostart::enabled(&context.config_path);
    let command = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let checked = if autostart { MF_CHECKED } else { MF_STRING };
        let stage = context.updater.stage();
        if let Some(release) = stage.release().filter(|_| !stage.busy()) {
            let label = HSTRING::from((text.install_version)(&release.version));
            let _ = AppendMenuW(menu, MF_STRING, COMMAND_UPDATE, &label);
        }
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            COMMAND_SETTINGS,
            &HSTRING::from(text.settings),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING | checked,
            COMMAND_AUTOSTART,
            &HSTRING::from(text.autostart.0),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let about = HSTRING::from(format!("{TITLE} {}", env!("CARGO_PKG_VERSION")));
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &about);
        let _ = AppendMenuW(menu, MF_STRING, COMMAND_QUIT, &HSTRING::from(text.quit));
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let _ = SetForegroundWindow(window);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            cursor.x,
            cursor.y,
            None,
            window,
            None,
        );
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        command.0 as usize
    };
    match command {
        COMMAND_SETTINGS => settings::show(&context),
        COMMAND_UPDATE => {
            settings::show_general(&context);
            context.updater.advance();
        }
        COMMAND_AUTOSTART => {
            let _ = autostart::set(!autostart, &context.config_path);
        }
        COMMAND_QUIT => {
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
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
    let taskbar_created = TRAY
        .try_with(|tray| {
            tray.try_borrow()
                .ok()
                .and_then(|tray| tray.as_ref().map(|tray| tray.taskbar_created))
        })
        .ok()
        .flatten();
    match message {
        WM_TRAY => match (lparam.0 & 0xFFFF) as u32 {
            NIN_SELECT | NIN_KEYSELECT => {
                if let Some(context) = context() {
                    settings::show(&context);
                }
            }
            NIN_BALLOONUSERCLICK => {
                if let Some(context) = context() {
                    settings::show_general(&context);
                }
            }
            WM_CONTEXTMENU => show_menu(window),
            _ => {}
        },
        WM_SHOW => {
            if let Some(context) = context() {
                settings::show(&context);
            }
        }
        WM_TIMER if wparam.0 == MOOD_TIMER => {
            refresh();
            follow_update(window);
        }
        WM_CLOSE => {
            settings::close();
            notify(window, NIM_DELETE);
            let _ = unsafe { DestroyWindow(window) };
        }
        WM_ENDSESSION if wparam.0 != 0 => settings::close(),
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if Some(message) == taskbar_created => {
            notify(window, NIM_ADD);
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}
