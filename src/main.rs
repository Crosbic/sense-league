#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    env,
    io::{Read, Write},
    net::TcpStream,
    path::{self, PathBuf},
    process::Command,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use rl_dualsense_haptics::{
    autostart,
    config::Config,
    engine::{self, Input, Options, SharedStatus, Status},
    server::{self, Context},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget},
    window::{Icon as WindowIcon, Theme, Window, WindowBuilder},
};
use tiny_http::Server;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use wry::{WebContext, WebView, WebViewBuilder};

const TITLE: &str = "RL DualSense Haptics";
const DATA_FOLDER: &str = "rl-dualsense-haptics";
const ICON_SIZE: u32 = 32;
const BLUE: [u8; 3] = [0x18, 0x73, 0xFF];
const ORANGE: [u8; 3] = [0xE0, 0x6A, 0x18];
const GREY: [u8; 3] = [0x6B, 0x72, 0x80];

enum UserEvent {
    Tray(TrayIconEvent),
    Menu(MenuEvent),
    Show,
}

struct Settings {
    _webview: WebView,
    _context: WebContext,
    window: Window,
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
        match (status.link, status.audio.is_some(), status.active) {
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
        let state = match self {
            Self::Playing => "игра подключена, отдача работает",
            Self::Trouble => "игра подключена, контроллер не найден",
            Self::Testing => "открыто окно настроек",
            Self::Sleeping => "ждёт запуска игры",
        };
        format!("{TITLE}: {state}")
    }
}

fn icon_pixels(color: [u8; 3]) -> Vec<u8> {
    let size = ICON_SIZE as usize;
    let center = (size as f32 - 1.0) / 2.0;
    let mut pixels = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let distance = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            let disc = (15.5 - distance).clamp(0.0, 1.0);
            let ring = (2.0 - (distance - 8.5).abs()).clamp(0.0, 1.0);
            let dot = (3.5 - distance).clamp(0.0, 1.0);
            let white = ring.max(dot);
            let offset = (y * size + x) * 4;
            for (channel, value) in color.iter().enumerate() {
                let mixed = f32::from(*value) * (1.0 - white) + 255.0 * white;
                pixels[offset + channel] = mixed.round() as u8;
            }
            pixels[offset + 3] = (disc * 255.0).round() as u8;
        }
    }
    pixels
}

fn tray_image(mood: Mood) -> Option<Icon> {
    Icon::from_rgba(icon_pixels(mood.color()), ICON_SIZE, ICON_SIZE).ok()
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn data_folder(variable: &str) -> Option<PathBuf> {
    env::var_os(variable).map(|root| PathBuf::from(root).join(DATA_FOLDER))
}

fn config_path(args: &[String]) -> PathBuf {
    let chosen = arg_value(args, "--config")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let local = PathBuf::from("config.json");
            let exe = env::current_exe().ok();
            let beside: Vec<PathBuf> = exe
                .iter()
                .flat_map(|exe| exe.ancestors().skip(1).take(3))
                .map(|folder| folder.join("config.json"))
                .collect();
            let fallback = data_folder("APPDATA")
                .map(|folder| folder.join("config.json"))
                .or_else(|| beside.first().cloned())
                .unwrap_or_else(|| local.clone());
            std::iter::once(local)
                .chain(beside)
                .find(|candidate| candidate.exists())
                .unwrap_or(fallback)
        });
    path::absolute(&chosen).unwrap_or(chosen)
}

fn show_running(port: u16) {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let request = format!(
        "POST /api/show HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(request.as_bytes());
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
}

fn open_settings(target: &EventLoopWindowTarget<UserEvent>, port: u16) -> Option<Settings> {
    let origin = format!("http://127.0.0.1:{port}");
    let page = format!("{origin}/");
    let icon = WindowIcon::from_rgba(icon_pixels(BLUE), ICON_SIZE, ICON_SIZE).ok();
    let window = WindowBuilder::new()
        .with_title(TITLE)
        .with_inner_size(LogicalSize::new(1120.0, 840.0))
        .with_min_inner_size(LogicalSize::new(420.0, 420.0))
        .with_theme(Some(Theme::Dark))
        .with_window_icon(icon)
        .build(target)
        .ok()?;
    let mut context = WebContext::new(data_folder("LOCALAPPDATA").map(|folder| folder.join("webview")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(page.as_str())
        .with_background_color((13, 17, 23, 255))
        .with_navigation_handler(move |url| url.starts_with(&origin))
        .build(&window);
    match webview {
        Ok(webview) => Some(Settings {
            _webview: webview,
            _context: context,
            window,
        }),
        Err(err) => {
            println!("webview: {err}");
            let _ = Command::new("explorer").arg(&page).spawn();
            None
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let background = args.iter().any(|arg| arg == "--background");
    let config_path = config_path(&args);
    let (config, config_error) = match Config::load_or_create(&config_path) {
        Ok(config) => (config, None),
        Err(err) => (Config::default(), Some(err.to_string())),
    };
    let port = config.app.ui_port;
    let server = match Server::http(("127.0.0.1", port)) {
        Ok(server) => server,
        Err(_) => {
            show_running(port);
            return;
        }
    };

    let status: SharedStatus = Arc::new(Mutex::new(Status {
        config_error,
        ..Status::default()
    }));
    let (tx, rx) = mpsc::channel();
    engine::spawn_stats(config.stats_url.clone(), tx.clone());
    let mut engine_thread = Some({
        let tx = tx.clone();
        let status = status.clone();
        let options = Options {
            config_path: config_path.clone(),
            dry: false,
            always_on: false,
            linger: false,
        };
        thread::spawn(move || {
            engine::run(config, options, tx, rx, status);
        })
    });

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |event| {
        let _ = proxy.send_event(UserEvent::Tray(event));
    }));
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = proxy.send_event(UserEvent::Menu(event));
    })));
    let proxy = event_loop.create_proxy();
    server::spawn(
        server,
        Context {
            port,
            config_path: config_path.clone(),
            inputs: tx.clone(),
            status: status.clone(),
            show: Box::new(move || {
                let _ = proxy.send_event(UserEvent::Show);
            }),
        },
    );

    let settings_item = MenuItem::new("Настройки", true, None);
    let autostart_item = CheckMenuItem::new(
        "Запускать вместе с Windows",
        true,
        autostart::enabled(&config_path),
        None,
    );
    let quit_item = MenuItem::new("Выход", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &settings_item,
        &autostart_item,
        &PredefinedMenuItem::separator(),
        &quit_item,
    ]);

    let mut mood = Mood::read(&status);
    let mut builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(mood.tooltip());
    if let Some(icon) = tray_image(mood) {
        builder = builder.with_icon(icon);
    }
    let mut tray: Option<TrayIcon> = builder.build().ok();
    let mut settings: Option<Settings> = None;
    let mut wants_window = !background || tray.is_none();
    let mut next_tick = Instant::now();

    event_loop.run(move |event, target, control_flow| {
        let mut show = std::mem::take(&mut wants_window);
        match event {
            Event::UserEvent(UserEvent::Show) => show = true,
            Event::UserEvent(UserEvent::Tray(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            })) => show = true,
            Event::UserEvent(UserEvent::Menu(event)) => {
                if event.id == *settings_item.id() {
                    show = true;
                } else if event.id == *autostart_item.id() {
                    let wanted = !autostart::enabled(&config_path);
                    let _ = autostart::set(wanted, &config_path);
                    autostart_item.set_checked(autostart::enabled(&config_path));
                } else if event.id == *quit_item.id() {
                    settings = None;
                    let _ = tx.send(Input::Quit);
                    if let Some(handle) = engine_thread.take() {
                        let _ = handle.join();
                    }
                    tray = None;
                    *control_flow = ControlFlow::Exit;
                    return;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => settings = None,
            _ => {}
        }

        if show {
            match &settings {
                Some(open) => {
                    open.window.set_minimized(false);
                    open.window.set_visible(true);
                    open.window.set_focus();
                }
                None => settings = open_settings(target, port),
            }
        }

        if Instant::now() >= next_tick {
            next_tick = Instant::now() + Duration::from_secs(1);
            let current = Mood::read(&status);
            if current != mood {
                mood = current;
                if let Some(tray) = &tray {
                    let _ = tray.set_icon(tray_image(mood));
                    let _ = tray.set_tooltip(Some(mood.tooltip()));
                }
            }
            autostart_item.set_checked(autostart::enabled(&config_path));
        }
        *control_flow = ControlFlow::WaitUntil(next_tick);
    });
}
