//! Developer tool for trying the audio engine without the server or tablet.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use pc_audio_mixer::audio::process::{Process, app_id};
use pc_audio_mixer::audio::{AudioHandle, policy};
use pc_audio_mixer::model::{App, Command, Device, Flow, MixerState};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, sleep, timeout_at};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_core::Interface;

#[derive(Parser)]
#[command(about = "Try out the audio engine. Apps and devices can be given by part of their name.")]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// List devices and mark the defaults.
    Devices,
    /// List apps with their volume and route.
    Apps,
    /// Print every change as it happens, as protocol JSON.
    Watch {
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Show live levels.
    Meters {
        #[arg(long)]
        seconds: Option<u64>,
    },
    /// Set a volume from 0 to 100. TARGET is an app, "master" or "mic".
    Volume { target: String, percent: f32 },
    /// Mute or unmute. TARGET is an app, "master" or "mic".
    Mute { target: String, state: Switch },
    /// Make a device the system default.
    Default {
        device: String,
        /// Also use it for calls.
        #[arg(long)]
        communications: bool,
    },
    /// Send an app to a device. "default" makes it follow the system default.
    Route { app: String, device: String },
    /// Show a device's spatial sound, or set it to a format or "off".
    Spatial { device: String, format: Option<String> },
    /// Move a playing app to another device, prove it moved, then move it back.
    RouteTest {
        app: String,
        device: String,
        /// How long to stay on the other device.
        #[arg(long, default_value_t = 3)]
        hold: u64,
    },
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Switch {
    On,
    Off,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let audio = AudioHandle::start()?;
    let state = audio.snapshot().await?.state;

    match cli.action {
        Action::Devices => print_devices(&state),
        Action::Apps => print_apps(&state),
        Action::Watch { seconds } => watch(&audio, deadline(seconds)).await?,
        Action::Meters { seconds } => meters(&audio, &state, deadline(seconds)).await?,
        Action::Volume { target, percent } => {
            ensure!((0.0..=100.0).contains(&percent), "the volume must be from 0 to 100");
            audio.send(level_command(&state, &target, Some(percent / 100.0), None)?, None).await?;
        }
        Action::Mute { target, state: switch } => {
            audio.send(level_command(&state, &target, None, Some(switch == Switch::On))?, None).await?;
        }
        Action::Default { device, communications } => {
            let device = find_device(&state, &device, None)?;
            let command = Command::SetDefaultDevice { flow: device.flow, device_id: device.id.clone(), communications };
            audio.send(command, None).await?;
            println!("The default is now {}", device.name);
        }
        Action::Route { app, device } => {
            let app = find_app(&state, &app)?;
            let device = match device.as_str() {
                "default" => None,
                name => Some(find_device(&state, name, Some(Flow::Output))?),
            };
            route(&audio, app, device.map(|d| d.id.clone())).await?;
            println!("{} now plays to {}", app.name, device.map_or("the system default", |d| &d.name));
        }
        Action::Spatial { device, format } => {
            let device = find_device(&state, &device, Some(Flow::Output))?;
            let spatial = device.spatial.as_ref().with_context(|| format!("{} has no spatial sound", device.name))?;
            let Some(query) = format else {
                for format in &spatial.formats {
                    let mark = if spatial.format.as_ref() == Some(&format.id) { '*' } else { ' ' };
                    println!(" {mark} {}", format.name);
                }
                println!("* = in use{}", if spatial.format.is_none() { " (now off)" } else { "" });
                return Ok(());
            };
            let format = match query.as_str() {
                "off" => None,
                name => {
                    let formats = spatial.formats.iter().map(|f| (f, f.id.as_str(), f.name.as_str()));
                    Some(pick(formats, name, "format")?)
                }
            };
            let command =
                Command::SetSpatialSound { device_id: device.id.clone(), format: format.map(|f| f.id.clone()) };
            audio.send(command, None).await?;
            println!("Spatial sound on {} is now {}", device.name, format.map_or("off", |f| &f.name));
        }
        Action::RouteTest { app, device, hold } => {
            let app = find_app(&state, &app)?;
            let device = find_device(&state, &device, Some(Flow::Output))?;
            route_test(&audio, &state, app, device, Duration::from_secs(hold)).await?;
        }
    }
    Ok(())
}

// ---- Finding things by name ----

fn find_app<'a>(state: &'a MixerState, query: &str) -> Result<&'a App> {
    pick(state.apps.iter().map(|app| (app, app.id.as_str(), app.name.as_str())), query, "app")
}

fn find_device<'a>(state: &'a MixerState, query: &str, flow: Option<Flow>) -> Result<&'a Device> {
    let devices = state.devices.iter().filter(|d| flow.is_none_or(|flow| d.flow == flow));
    pick(devices.map(|d| (d, d.id.as_str(), d.name.as_str())), query, "device")
}

/// An exact name or ID wins. Otherwise part of a name works if only one fits.
fn pick<'a, T>(items: impl Iterator<Item = (T, &'a str, &'a str)>, query: &str, kind: &str) -> Result<T> {
    let query = query.to_lowercase();
    let mut partial = Vec::new();
    for (item, id, name) in items {
        let lower = name.to_lowercase();
        if lower == query || id.eq_ignore_ascii_case(&query) {
            return Ok(item);
        }
        if lower.contains(&query) {
            partial.push((item, name));
        }
    }
    if partial.len() > 1 {
        let names: Vec<_> = partial.iter().map(|(_, name)| *name).collect();
        bail!("more than one {kind} matches \"{query}\": {}", names.join(", "));
    }
    partial.pop().map(|(item, _)| item).with_context(|| format!("no {kind} matches \"{query}\""))
}

fn level_command(state: &MixerState, target: &str, volume: Option<f32>, muted: Option<bool>) -> Result<Command> {
    Ok(match target {
        "master" => Command::SetMaster { volume, muted },
        "mic" => Command::SetMic { volume, muted },
        app => Command::SetApp { id: find_app(state, app)?.id.clone(), volume, muted },
    })
}

// ---- Printing ----

fn device_name<'a>(state: &'a MixerState, id: &'a str) -> &'a str {
    state.devices.iter().find(|d| d.id == id).map_or(id, |d| &d.name)
}

fn print_devices(state: &MixerState) {
    for (flow, title) in [(Flow::Output, "Outputs"), (Flow::Input, "Inputs")] {
        println!("{title}");
        for device in state.devices.iter().filter(|d| d.flow == flow) {
            let mark = if state.defaults.get(flow) == Some(&device.id) { '*' } else { ' ' };
            println!(" {mark} {}", device.name);
        }
    }
    println!("* = default");
}

fn print_apps(state: &MixerState) {
    for app in &state.apps {
        println!(
            "{:<34} {:>3.0}% {:<6} {:<8} -> {}",
            app.name.chars().take(34).collect::<String>(),
            app.level.volume * 100.0,
            if app.level.muted { "muted" } else { "" },
            if app.active { "playing" } else { "" },
            app.route.as_deref().map_or("default", |id| device_name(state, id)),
        );
    }
}

fn deadline(seconds: Option<u64>) -> Instant {
    Instant::now() + Duration::from_secs(seconds.unwrap_or(24 * 60 * 60))
}

async fn watch(audio: &AudioHandle, until: Instant) -> Result<()> {
    let (snapshot, mut events) = audio.watch().await?;
    println!("{}", serde_json::to_string(&snapshot)?);
    while let Ok(event) = timeout_at(until, events.recv()).await {
        match event {
            Ok(event) if event.seq > snapshot.seq => println!("{}", serde_json::to_string(&*event)?),
            Ok(_) => {}
            Err(RecvError::Lagged(missed)) => println!("(missed {missed} events)"),
            Err(RecvError::Closed) => break,
        }
    }
    Ok(())
}

async fn meters(audio: &AudioHandle, state: &MixerState, until: Instant) -> Result<()> {
    let mut meters = audio.meters();
    let started = Instant::now();
    let mut frames = 0u32;
    while let Ok(Ok(())) = timeout_at(until, meters.frames.changed()).await {
        frames += 1;
        let peaks = meters.frames.borrow_and_update().clone();
        let mut line = format!("master {}  mic {}", bar(peaks.master), bar(peaks.mic));
        for (id, peak) in &peaks.apps {
            let name = state.apps.iter().find(|a| &a.id == id).map_or(id.as_str(), |a| &a.name);
            line += &format!("  {name} {}", bar(*peak));
        }
        println!("{line}");
    }
    println!("{:.1} changed frames per second", f64::from(frames) / started.elapsed().as_secs_f64());
    Ok(())
}

fn bar(peak: f32) -> String {
    format!("{:<10}{peak:.3}", "#".repeat((peak * 10.0).ceil() as usize))
}

// ---- Routing ----

async fn route(audio: &AudioHandle, app: &App, device_id: Option<String>) -> Result<()> {
    Ok(audio.send(Command::RouteApp { id: app.id.clone(), device_id }, None).await?)
}

async fn route_test(audio: &AudioHandle, state: &MixerState, app: &App, target: &Device, hold: Duration) -> Result<()> {
    if let Some(original) = &app.route {
        // Otherwise it could not be put back afterwards.
        ensure!(
            state.devices.iter().any(|d| &d.id == original),
            "{} is routed to a device that is not connected, so its route could not be restored",
            app.name
        );
    }

    let before = locate(&app.id).await?;
    report(state, "Before", &before);
    ensure!(is_heard(&before), "{} is silent. Play something in it first", app.name);
    ensure!(!before.contains_key(&target.id), "{} already plays to {}. Pick another device", app.name, target.name);

    println!("Routing {} to {}", app.name, target.name);
    // Ctrl+C must not leave the app on the wrong device.
    let outcome = tokio::select! {
        outcome = check_move(audio, state, app, target, hold) => outcome,
        _ = tokio::signal::ctrl_c() => Err(anyhow::anyhow!("interrupted")),
    };

    println!("Restoring the original route");
    route(audio, app, app.route.clone()).await.context("COULD NOT RESTORE THE ORIGINAL ROUTE")?;
    let restored = audio.snapshot().await?.state.apps.into_iter().find(|a| a.id == app.id);
    if let Some(restored) = restored {
        ensure!(restored.route == app.route, "the original route was not restored");
    }
    outcome?;

    let after = wait_until(&app.id, |now| is_heard(now) && !now.contains_key(&target.id)).await?;
    report(state, "After", &after);
    ensure!(!after.contains_key(&target.id), "{} did not move back", app.name);
    println!("PASS: {} moved to {} and back", app.name, target.name);
    Ok(())
}

async fn check_move(audio: &AudioHandle, state: &MixerState, app: &App, target: &Device, hold: Duration) -> Result<()> {
    route(audio, app, Some(target.id.clone())).await?;
    let during = wait_until(&app.id, |now| now.contains_key(&target.id)).await?;
    report(state, "During", &during);
    ensure!(
        during.contains_key(&target.id),
        "FAIL: Windows accepted the route, but {} is not playing on {}. \
         It may pick its own device, or need its playback restarted",
        app.name,
        target.name
    );
    sleep(hold).await;
    Ok(())
}

/// Loudest recent peak of one app on each device where it makes sound.
type Heard = BTreeMap<String, f32>;

fn is_heard(heard: &Heard) -> bool {
    !heard.is_empty()
}

fn report(state: &MixerState, label: &str, heard: &Heard) {
    if heard.is_empty() {
        println!("{label}: silent");
    }
    for (device, peak) in heard {
        println!("{label}: playing on {} (peak {peak:.3})", device_name(state, device));
    }
}

/// Gives a player a few seconds to move its stream. Returns the last look.
async fn wait_until(app: &str, done: impl Fn(&Heard) -> bool) -> Result<Heard> {
    let give_up = Instant::now() + Duration::from_secs(6);
    loop {
        let heard = locate(app).await?;
        if done(&heard) || Instant::now() > give_up {
            return Ok(heard);
        }
    }
}

/// Asks WASAPI directly, not through the engine, so the engine is not marking
/// its own homework.
async fn locate(app: &str) -> Result<Heard> {
    let app = app.to_owned();
    Ok(tokio::task::spawn_blocking(move || {
        // SAFETY: balanced by CoUninitialize below. `sample` releases its COM
        // objects before returning.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let heard = sample(&app);
            CoUninitialize();
            heard
        }
    })
    .await??)
}

/// SAFETY: COM must be initialised on this thread.
unsafe fn sample(app: &str) -> windows_core::Result<Heard> {
    let mut heard = Heard::new();
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let outputs = devices.EnumAudioEndpoints(policy::data_flow(Flow::Output), DEVICE_STATE_ACTIVE)?;
        let mut meters = Vec::new();
        for index in 0..outputs.GetCount()? {
            let device = outputs.Item(index)?;
            let raw_id = device.GetId()?;
            let id = String::from_utf16_lossy(raw_id.as_wide());
            CoTaskMemFree(Some(raw_id.0.cast()));
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for index in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
                let path = session.GetProcessId().and_then(Process::open).and_then(|p| p.path());
                if path.is_ok_and(|path| app_id(&path) == app) {
                    meters.push((id.clone(), session.cast::<IAudioMeterInformation>()?, session));
                }
            }
        }
        for _ in 0..25 {
            for (device, meter, session) in &meters {
                // A stopped session's meter can hold its last value.
                if session.GetState()? != AudioSessionStateActive {
                    continue;
                }
                let peak = meter.GetPeakValue()?;
                if peak > 0.000_1 {
                    let loudest = heard.entry(device.clone()).or_default();
                    *loudest = loudest.max(peak);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Ok(heard)
}
