//! PC Audio Mixer: a tray program that lets paired tablets control this PC's
//! audio.
#![windows_subsystem = "windows"]

use std::fs::File;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use pc_audio_mixer::audio::AudioHandle;
use pc_audio_mixer::config::ConfigStore;
use pc_audio_mixer::discovery::Announcement;
use pc_audio_mixer::media::MediaHandle;
use pc_audio_mixer::server::Server;
use pc_audio_mixer::tray;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_core::{HSTRING, Owned};

#[derive(Parser)]
struct Options {
    /// Where settings and the log are kept.
    #[arg(long)]
    config_dir: Option<PathBuf>,
}

fn main() {
    if let Err(error) = run() {
        tracing::error!("{error:#}");
        tray::show_message(&format!("{error:#}"), true);
    }
}

fn run() -> Result<()> {
    let options = Options::parse();
    // SAFETY: called before any window exists.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let dir = match options.config_dir {
        Some(dir) => dir,
        None => PathBuf::from(std::env::var_os("APPDATA").context("APPDATA is not set")?).join("pc-audio-mixer"),
    };
    let config = ConfigStore::load(&dir).with_context(|| format!("Cannot use the folder {}", dir.display()))?;
    let port = config.port();
    let Some(_running) = claim_port(port)? else {
        tray::show_message("PC Audio Mixer is already running. Look for it in the system tray.", false);
        return Ok(());
    };
    start_log(&dir)?;

    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let config_path = config.path().display().to_string();
    let listener = runtime
        .block_on(TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)))
        .with_context(|| format!("Port {port} is in use. Choose another in {config_path}"))?;
    let audio = AudioHandle::start().context("Cannot start audio control")?;
    let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".to_owned());
    let server = Server::new(audio, MediaHandle::start(), config, name);
    tracing::info!(port, "listening");
    runtime.spawn(server.clone().run(listener));

    // Not fatal: the QR code and the address still work.
    let announcement = Announcement::start(&server.config.server_id(), &server.name, port)
        .inspect_err(|error| tracing::error!(%error, "cannot announce on the network"));

    let result = tray::run(&server);
    drop(announcement);
    runtime.shutdown_timeout(Duration::from_secs(1));
    result
}

/// Makes sure only one copy serves this port. `None` if another already does.
fn claim_port(port: u16) -> Result<Option<Owned<HANDLE>>> {
    // SAFETY: the name outlives the call, and `Owned` closes the handle.
    unsafe {
        let mutex = Owned::new(CreateMutexW(None, false, &HSTRING::from(format!(r"Local\pc-audio-mixer-{port}")))?);
        Ok((GetLastError() != ERROR_ALREADY_EXISTS).then_some(mutex))
    }
}

/// There is no console, so messages go to a file. It starts over each time.
fn start_log(dir: &std::path::Path) -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let file = File::create(dir.join("server.log")).context("Cannot write the log")?;
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(Mutex::new(file)).init();
    Ok(())
}
