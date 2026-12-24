#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    env, io,
    path::{self, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use rl_dualsense_haptics::{
    config::Config,
    engine::{self, Input, Options, SharedStatus, Status},
    lang,
    tray::{self, Context},
    update::Updater,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::CreateMutexW,
    },
    core::w,
};

const DATA_FOLDER: &str = "rl-dualsense-haptics";

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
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
            let fallback = env::var_os("APPDATA")
                .map(|root| PathBuf::from(root).join(DATA_FOLDER).join("config.json"))
                .or_else(|| beside.first().cloned())
                .unwrap_or_else(|| local.clone());
            std::iter::once(local)
                .chain(beside)
                .find(|candidate| candidate.exists())
                .unwrap_or(fallback)
        });
    path::absolute(&chosen).unwrap_or(chosen)
}

fn single_instance() -> (Option<HANDLE>, bool) {
    unsafe {
        let mutex = CreateMutexW(None, false, w!(r"Local\Crosbic.SenseLeague"));
        let taken = mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS;
        (mutex.ok(), taken)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let background = args.iter().any(|arg| arg == "--background");
    let (mutex, already_running) = single_instance();
    if already_running {
        for _ in 0..30 {
            if background || tray::show_running() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        return ExitCode::SUCCESS;
    }

    let config_path = config_path(&args);
    let (config, config_error) = match Config::load_or_create(&config_path) {
        Ok(config) => (config, None),
        Err(err) => (Config::default(), Some(err.to_string())),
    };
    lang::choose(config.look.language.as_deref());
    let status: SharedStatus = Arc::new(Mutex::new(Status {
        config_error,
        ..Status::default()
    }));
    let updater = Updater::start(config.update.check);
    let (tx, rx) = mpsc::channel();
    engine::spawn_stats(config.stats_url.clone(), tx.clone());
    let engine_thread = thread::spawn({
        let tx = tx.clone();
        let status = status.clone();
        let options = Options {
            config_path: config_path.clone(),
            dry: false,
            always_on: false,
            linger: false,
        };
        move || {
            engine::run(config, options, tx, rx, status);
        }
    });

    let context = Context {
        config_path: config_path.clone(),
        inputs: tx.clone(),
        status,
        updater: updater.clone(),
    };
    let result = tray::run(context, !background).map_err(io::Error::from);
    let _ = tx.send(Input::Quit);
    let _ = engine_thread.join();
    if let Some(mutex) = mutex {
        let _ = unsafe { CloseHandle(mutex) };
    }
    match result.and_then(|()| updater.restart(&config_path)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            println!("tray: {err}");
            ExitCode::FAILURE
        }
    }
}
