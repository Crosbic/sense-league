use std::{
    ffi::c_void,
    fs, io,
    path::{Path, PathBuf},
    process::Command as Process,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use windows::{
    Win32::{
        Networking::WinHttp::{
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
            WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
            WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
            WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
        },
        Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    },
    core::{Error, HSTRING, PCWSTR, w},
};

const LATEST: &str = "https://api.github.com/repos/Crosbic/sense-league/releases/latest";
const DOWNLOADS: &str = "https://github.com/Crosbic/sense-league/releases/download/";
const PAGES: &str = "https://github.com/Crosbic/sense-league/releases/";
const FIRST_CHECK: Duration = Duration::from_secs(10);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(30 * 60);
const REPLY_LIMIT: usize = 1 << 20;
const PROGRAM_LIMIT: usize = 64 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    url: String,
    size: usize,
    digest: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Network(String),
    Damaged,
    Write(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Stage {
    #[default]
    Unknown,
    Checking,
    Latest,
    Available(Release),
    Loading(Release, u8),
    Ready,
    Failed(Option<Release>, Problem),
}

impl Stage {
    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Available(release) | Self::Loading(release, _) => Some(release),
            Self::Failed(release, _) => release.as_ref(),
            _ => None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Loading(..) | Self::Ready)
    }
}

enum Command {
    Check,
    Install(Release),
    Automatic(bool),
}

#[derive(Clone)]
pub struct Updater {
    exe: Option<PathBuf>,
    stage: Arc<Mutex<Stage>>,
    reopen: Arc<AtomicBool>,
    commands: Sender<Command>,
}

impl Updater {
    pub fn start(automatic: bool) -> Self {
        let (commands, inbox) = mpsc::channel();
        let updater = Self {
            exe: std::env::current_exe().ok(),
            stage: Arc::default(),
            reopen: Arc::default(),
            commands,
        };
        if let Some(exe) = updater.exe.clone() {
            let stage = updater.stage.clone();
            thread::spawn(move || work(&exe, &stage, &inbox, automatic));
        }
        updater
    }

    pub fn stage(&self) -> Stage {
        self.stage
            .lock()
            .map(|stage| stage.clone())
            .unwrap_or_default()
    }

    pub fn advance(&self) {
        let Ok(mut stage) = self.stage.lock() else {
            return;
        };
        if stage.busy() {
            return;
        }
        let command = match stage.release().cloned() {
            Some(release) => {
                *stage = Stage::Loading(release.clone(), 0);
                Command::Install(release)
            }
            None => {
                *stage = Stage::Checking;
                Command::Check
            }
        };
        let _ = self.commands.send(command);
    }

    pub fn automatic(&self, enabled: bool) {
        let _ = self.commands.send(Command::Automatic(enabled));
    }

    pub fn reopen_window(&self, reopen: bool) {
        self.reopen.store(reopen, Ordering::Relaxed);
    }

    pub fn restart(&self, config_path: &Path) -> io::Result<()> {
        let Some(exe) = self.exe.as_deref().filter(|_| self.stage() == Stage::Ready) else {
            return Ok(());
        };
        let start = || {
            let mut process = Process::new(exe);
            process.arg("--config").arg(config_path);
            if !self.reopen.load(Ordering::Relaxed) {
                process.arg("--background");
            }
            process.spawn().map(drop)
        };
        start().or_else(|_| {
            fs::rename(beside(exe, "old"), exe)?;
            start()
        })
    }
}

fn work(exe: &Path, stage: &Mutex<Stage>, inbox: &Receiver<Command>, automatic: bool) {
    let set = |next: Stage| {
        if let Ok(mut stage) = stage.lock() {
            *stage = next;
        }
    };
    let start = Instant::now() + FIRST_CHECK;
    let mut due = automatic.then_some(start);
    let mut clean = false;
    loop {
        let wake = if clean { due } else { Some(start) };
        let command = match wake {
            Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match command {
            Ok(Command::Check) => {
                set(match latest() {
                    Ok(Some(release)) => Stage::Available(release),
                    Ok(None) => Stage::Latest,
                    Err(error) => Stage::Failed(None, Problem::Network(error)),
                });
            }
            Ok(Command::Automatic(enabled)) => {
                due = enabled.then(Instant::now);
            }
            Ok(Command::Install(release)) => {
                let progress = |percent| set(Stage::Loading(release.clone(), percent));
                match install(exe, &release, progress) {
                    Ok(()) => {
                        println!("update: {} installed", release.version);
                        set(Stage::Ready);
                        return;
                    }
                    Err(problem) => {
                        println!("update: {problem:?}");
                        set(Stage::Failed(Some(release), problem));
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if !std::mem::replace(&mut clean, true) {
                    let _ = fs::remove_file(beside(exe, "old"));
                    let _ = fs::remove_file(beside(exe, "new"));
                }
                if due.is_none_or(|at| at > Instant::now()) {
                    continue;
                }
                let pause = match latest() {
                    Ok(Some(release)) => {
                        set(Stage::Available(release));
                        DAY
                    }
                    Ok(None) => {
                        set(Stage::Latest);
                        DAY
                    }
                    Err(error) => {
                        println!("update: {error}");
                        RETRY
                    }
                };
                due = Some(Instant::now() + pause);
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Reply {
    tag_name: String,
    html_url: String,
    assets: Vec<Asset>,
}

fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut number = [0; 3];
    for (index, slot) in number.iter_mut().enumerate() {
        match parts.next() {
            Some(part) => *slot = part.parse().ok()?,
            None if index > 0 => break,
            None => return None,
        }
    }
    parts.next().is_none().then_some(number)
}

fn newer(reply: Reply, current: &str) -> Option<Release> {
    if number(&reply.tag_name)? <= number(current)? || !reply.html_url.starts_with(PAGES) {
        return None;
    }
    let asset = reply.assets.into_iter().find(|asset| {
        asset.name.starts_with("SenseLeague")
            && asset.name.ends_with(".exe")
            && asset.browser_download_url.starts_with(DOWNLOADS)
    })?;
    let digest = asset.digest?.strip_prefix("sha256:")?.to_lowercase();
    let fits = digest.len() == 64 && (1..=PROGRAM_LIMIT).contains(&asset.size);
    fits.then(|| Release {
        version: reply.tag_name.trim_start_matches('v').to_string(),
        page: reply.html_url,
        url: asset.browser_download_url,
        size: asset.size,
        digest,
    })
}

fn latest() -> Result<Option<Release>, String> {
    let body = fetch(LATEST, REPLY_LIMIT, |_| {})?;
    let reply: Reply = serde_json::from_slice(&body).map_err(|error| error.to_string())?;
    Ok(newer(reply, env!("CARGO_PKG_VERSION")))
}

fn install(exe: &Path, release: &Release, progress: impl Fn(u8)) -> Result<(), Problem> {
    let mut shown = 0;
    let program = fetch(&release.url, release.size, |length| {
        let percent = (length * 100 / release.size) as u8;
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    })
    .map_err(Problem::Network)?;
    if program.len() != release.size || sha256(&program).as_deref() != Some(&release.digest) {
        return Err(Problem::Damaged);
    }
    swap(exe, &program).map_err(|error| Problem::Write(error.to_string()))
}

fn sha256(bytes: &[u8]) -> Option<String> {
    let mut digest = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut digest) };
    status
        .is_ok()
        .then(|| digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    name.into()
}

fn swap(exe: &Path, program: &[u8]) -> io::Result<()> {
    let (old, new) = (beside(exe, "old"), beside(exe, "new"));
    let result = fs::write(&new, program).and_then(|()| {
        fs::rename(exe, &old)?;
        fs::rename(&new, exe).inspect_err(|_| {
            let _ = fs::rename(&old, exe);
        })
    });
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

fn said(error: Error) -> String {
    match error.message() {
        message if message.is_empty() => format!("error {}", error.code().0 & 0xFFFF),
        message => message,
    }
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() {
            Err(said(Error::from_thread()))
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn address(url: &str) -> Option<(bool, &str, u16, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let secure = scheme == "https";
    let (place, path) = rest.split_at(rest.find('/')?);
    let (host, port) = match place.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (place, if secure { 443 } else { 80 }),
    };
    Some((secure, host, port, path))
}

fn fetch(url: &str, limit: usize, mut progress: impl FnMut(usize)) -> Result<Vec<u8>, String> {
    let (secure, host, port, path) = address(url).ok_or("bad address")?;
    let flags = if secure {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    let agent = HSTRING::from(concat!("SenseLeague/", env!("CARGO_PKG_VERSION")));
    unsafe {
        let session = Handle::new(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000).map_err(said)?;
        let link = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            link.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null::<PCWSTR>(),
            flags,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(said)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(said)?;
        let (mut code, mut length) = (0u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some(&raw mut code as _),
            &mut length,
            std::ptr::null_mut(),
        )
        .map_err(said)?;
        if code != 200 {
            return Err(format!("HTTP {code}"));
        }
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 << 10];
        loop {
            let mut count = 0;
            let room = chunk.len() as u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), room, &mut count)
                .map_err(said)?;
            if count == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&chunk[..count as usize]);
            if body.len() > limit {
                return Err("reply is too long".to_string());
            }
            progress(body.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(tag: &str, url: &str, digest: Option<&str>) -> Reply {
        Reply {
            tag_name: tag.to_string(),
            html_url: format!("{PAGES}tag/{tag}"),
            assets: vec![Asset {
                name: "SenseLeague.exe".to_string(),
                size: 10,
                digest: digest.map(str::to_string),
                browser_download_url: url.to_string(),
            }],
        }
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(number("v1.10") > number("1.9.3"));
        assert_eq!(number("v1.3"), number("1.3.0"));
        for bad in ["", "v", "1.x", "1.2.3.4", "nightly"] {
            assert_eq!(number(bad), None);
        }
    }

    #[test]
    fn only_a_newer_release_with_a_checksum_from_our_page_is_offered() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let url = format!("{DOWNLOADS}v1.4/SenseLeague.exe");
        let offered = |tag, url: &str, digest| newer(reply(tag, url, digest), "1.3.0");
        assert_eq!(offered("v1.4", &url, Some(&digest)).unwrap().version, "1.4");
        assert_eq!(offered("v1.3", &url, Some(&digest)), None);
        assert_eq!(offered("v1.2", &url, Some(&digest)), None);
        assert_eq!(offered("v1.4", &url, None), None);
        assert_eq!(offered("v1.4", &url, Some("sha256:12")), None);
        let foreign = "https://example.com/SenseLeague.exe";
        assert_eq!(offered("v1.4", foreign, Some(&digest)), None);
    }

    #[test]
    fn checksum_matches_the_known_one() {
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256(b"abc").as_deref(), Some(expected));
    }

    #[test]
    fn swap_keeps_the_old_program_nearby() {
        let folder = std::env::temp_dir().join(format!("sense-league-swap-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("SenseLeague.exe");
        assert!(swap(&exe, b"new").is_err());
        assert!(!beside(&exe, "new").exists());
        fs::write(&exe, b"old").unwrap();
        swap(&exe, b"new").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(beside(&exe, "old")).unwrap(), b"old");
        fs::remove_dir_all(&folder).unwrap();
    }
}
