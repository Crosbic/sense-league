use std::{
    env, io,
    path::{self, Path},
};

use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ},
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "RLDualSenseHaptics";

fn command(config_path: &Path) -> io::Result<String> {
    let exe = env::current_exe()?;
    let config = path::absolute(config_path)?;
    Ok(format!(
        "\"{}\" --config \"{}\" --background",
        exe.display(),
        config.display()
    ))
}

pub fn enabled(config_path: &Path) -> bool {
    let stored = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .and_then(|key| key.get_value::<String, _>(VALUE));
    match (stored, command(config_path)) {
        (Ok(stored), Ok(expected)) => stored == expected,
        _ => false,
    }
}

pub fn set(enabled: bool, config_path: &Path) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
    if enabled {
        key.set_value(VALUE, &command(config_path)?)
    } else {
        match key.delete_value(VALUE) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }
}
