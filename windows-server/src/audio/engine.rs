//! The audio thread. It owns every COM object; nothing here leaves it.

use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::time::{MissedTickBehavior, interval};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::Audio::{IAudioSessionControl, IAudioSessionControl2};
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_core::Interface;

use super::AudioError;
use super::callbacks::OsEvent;
use super::devices::{Devices, Endpoint};
use super::policy::{self, AppRouter};
use super::process::{self, Process};
use super::sessions::{Session, SessionWatch, identify};
use super::spatial::SpatialWatch;
use crate::model::{
    App, Command, Defaults, Device, Event, Flow, Level, MixerState, Origin, Peaks, Program, SYSTEM_SOUNDS_ID, Snapshot,
    diff,
};

const METER_PERIOD: Duration = Duration::from_millis(33);
/// Windows does not announce routes changed in its own Settings app, nor
/// reliably announce a program that was killed. Both are checked this often,
/// and only while someone is listening.
const HOUSEKEEPING_PERIOD: Duration = Duration::from_secs(3);
/// Quieter than this counts as silence (about -66 dB).
const SILENCE: f32 = 0.0005;

type Reply = oneshot::Sender<Result<(), AudioError>>;

pub enum Request {
    Command { command: Command, origin: Option<Origin>, reply: Reply },
    Snapshot(oneshot::Sender<Snapshot>),
    MetersOn,
    MetersOff,
}

/// The engine's side of every channel. Outlives a crash of the engine itself.
pub struct Channels {
    pub requests: mpsc::UnboundedReceiver<Request>,
    pub events: broadcast::Sender<Arc<Event>>,
    pub peaks: watch::Sender<Peaks>,
}

struct ComApartment;

impl ComApartment {
    fn enter() -> windows_core::Result<Self> {
        // SAFETY: first COM call on a thread this module created. `drop`
        // balances it.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: balances the successful call in `enter`.
        unsafe { CoUninitialize() }
    }
}

/// Asks Windows for 1 ms timers. With the default, meter frames arrive an uneven
/// 26 to 47 ms apart instead of a steady 33. Costs a little power, so it is held
/// only while meters run.
struct FineTimer;

impl FineTimer {
    fn start() -> Self {
        // SAFETY: no preconditions. `drop` balances it.
        unsafe { timeBeginPeriod(1) };
        Self
    }
}

impl Drop for FineTimer {
    fn drop(&mut self) {
        // SAFETY: balances the call in `start`.
        unsafe { timeEndPeriod(1) };
    }
}

/// Counters that survive an engine restart.
#[derive(Default)]
struct Progress {
    seq: u64,
    meter_clients: usize,
}

/// Body of the audio thread. Returns once every `AudioHandle` is gone.
pub fn run(mut channels: Channels, ready: std::sync::mpsc::Sender<Result<(), AudioError>>) {
    let started = ComApartment::enter().map_err(AudioError::from).and_then(|com| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|error| AudioError::Internal(error.to_string()))?;
        Ok((com, runtime, Engine::new()?))
    });
    // `_com` is declared first in the tuple pattern's scope and so outlives
    // the engine, which must release its COM objects before COM shuts down.
    let (_com, runtime, engine) = match started {
        Ok(started) => started,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _ = ready.send(Ok(()));

    let mut progress = Progress::default();
    let mut next = Some(engine);
    loop {
        if let Some(engine) = next.take() {
            let run = AssertUnwindSafe(|| runtime.block_on(engine.run(&mut channels, &mut progress)));
            if catch_unwind(run).is_ok() {
                return;
            }
            tracing::error!("audio engine crashed, restarting");
            // The gap makes every client ask for a fresh snapshot.
            progress.seq += 1;
        }
        std::thread::sleep(Duration::from_secs(1));
        match Engine::new() {
            Ok(engine) => next = Some(engine),
            Err(error) => tracing::error!(%error, "audio engine could not restart, retrying"),
        }
    }
}

struct AppInfo {
    name: String,
    route: Option<String>,
    program: Option<Program>,
    icon_rev: Option<String>,
}

impl AppInfo {
    fn new(name: String, program: Option<Program>) -> Self {
        let icon_rev = program.as_ref().map(|program| process::icon_rev(&program.path));
        Self { name, route: None, program, icon_rev }
    }
}

struct Engine {
    os_tx: mpsc::UnboundedSender<OsEvent>,
    os_rx: mpsc::UnboundedReceiver<OsEvent>,
    /// `None` when this Windows version has no routing interface we know.
    router: Option<AppRouter>,
    output: Option<Endpoint>,
    input: Option<Endpoint>,
    watches: HashMap<String, SessionWatch>,
    spatial: HashMap<String, SpatialWatch>,
    sessions: BTreeMap<u64, Session>,
    next_key: u64,
    apps: HashMap<String, AppInfo>,
    /// `None` when Windows will not let us open that process.
    processes: HashMap<u32, Option<Process>>,
    device_list: Vec<Device>,
    defaults: Defaults,
    published: MixerState,
    devices: Devices,
}

impl Engine {
    fn new() -> Result<Self, AudioError> {
        let (os_tx, os_rx) = mpsc::unbounded_channel();
        let router = AppRouter::new()
            .inspect_err(|error| tracing::warn!(%error, "per-app routing is not available on this Windows version"))
            .ok();
        let mut engine = Self {
            devices: Devices::new(os_tx.clone())?,
            os_tx,
            os_rx,
            router,
            output: None,
            input: None,
            watches: HashMap::new(),
            spatial: HashMap::new(),
            sessions: BTreeMap::new(),
            next_key: 0,
            apps: HashMap::new(),
            processes: HashMap::new(),
            device_list: Vec::new(),
            defaults: Defaults::default(),
            published: MixerState::default(),
        };
        engine.scan_devices()?;
        engine.refresh_routes();
        engine.published = engine.state();
        Ok(engine)
    }

    async fn run(mut self, channels: &mut Channels, progress: &mut Progress) {
        let mut requests = Vec::new();
        let mut os_events = Vec::new();
        let mut meters = interval(METER_PERIOD);
        meters.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut housekeeping = interval(HOUSEKEEPING_PERIOD);
        housekeeping.set_missed_tick_behavior(MissedTickBehavior::Delay);

        let mut fine_timer = None;

        loop {
            if progress.meter_clients == 0 {
                fine_timer = None;
            } else if fine_timer.is_none() {
                fine_timer = Some(FineTimer::start());
            }
            tokio::select! {
                count = channels.requests.recv_many(&mut requests, 64) => {
                    if count == 0 {
                        return;
                    }
                    self.handle_requests(&mut requests, channels, progress);
                }
                _ = self.os_rx.recv_many(&mut os_events, 256) => {
                    self.handle_os_events(&mut os_events);
                    self.publish(channels, progress, None);
                }
                _ = meters.tick(), if progress.meter_clients > 0 => {
                    let peaks = self.read_peaks();
                    channels.peaks.send_if_modified(|current| {
                        let changed = *current != peaks;
                        *current = peaks;
                        changed
                    });
                }
                _ = housekeeping.tick(), if channels.events.receiver_count() > 0 => {
                    self.housekeeping();
                    self.publish(channels, progress, None);
                }
            }
        }
    }

    // ---- Requests from clients ----

    fn handle_requests(&mut self, requests: &mut Vec<Request>, channels: &Channels, progress: &mut Progress) {
        let mut queue = std::mem::take(requests).into_iter();
        while let Some(request) = queue.next() {
            match request {
                Request::Command { command, origin, reply } => {
                    let superseded = queue.as_slice().iter().any(
                        |later| matches!(later, Request::Command { command: later, .. } if command.superseded_by(later)),
                    );
                    let result = if superseded { Ok(()) } else { self.execute(&command) };
                    // Publish first, so a client sees its change before the ack.
                    self.publish(channels, progress, origin);
                    let _ = reply.send(result);
                }
                Request::Snapshot(reply) => {
                    self.housekeeping();
                    self.publish(channels, progress, None);
                    let _ = reply.send(Snapshot { seq: progress.seq, state: self.published.clone() });
                }
                Request::MetersOn => progress.meter_clients += 1,
                Request::MetersOff => {
                    progress.meter_clients = progress.meter_clients.saturating_sub(1);
                    if progress.meter_clients == 0 {
                        // Or the next client would first see an old frame.
                        channels.peaks.send_replace(Peaks::default());
                    }
                }
            }
        }
    }

    fn execute(&mut self, command: &Command) -> Result<(), AudioError> {
        match command {
            Command::SetMaster { volume, muted } => {
                let volume = check_volume(*volume)?;
                let output = self.output.as_mut().ok_or(AudioError::DeviceNotFound)?;
                Ok(output.set(volume, *muted)?)
            }
            Command::SetMic { volume, muted } => {
                let volume = check_volume(*volume)?;
                let input = self.input.as_mut().ok_or(AudioError::DeviceNotFound)?;
                Ok(input.set(volume, *muted)?)
            }
            Command::SetApp { id, volume, muted } => self.set_app(id, check_volume(*volume)?, *muted),
            Command::RouteApp { id, device_id } => self.route_app(id, device_id.as_deref()),
            Command::SetDefaultDevice { flow, device_id, communications } => {
                let device = self.find_device(device_id, *flow)?.id.clone();
                policy::set_default_device(&device, *communications)?;
                self.scan_devices()
            }
            Command::SetSpatialSound { device_id, format } => {
                let device = &self.find_device(device_id, Flow::Output)?.id;
                let spatial = self
                    .spatial
                    .get(device)
                    .ok_or_else(|| AudioError::SpatialRefused("This device does not support spatial sound.".into()))?;
                spatial.set(format.as_deref())?;
                self.scan_devices()
            }
        }
    }

    fn set_app(&mut self, id: &str, volume: Option<f32>, muted: Option<bool>) -> Result<(), AudioError> {
        // One session can be on its way out while the others are fine, so this
        // fails only if none of them took the change.
        let mut result = Err(AudioError::AppNotFound);
        for session in self.sessions.values_mut().filter(|session| session.app_id == id) {
            match session.set(volume, muted) {
                Ok(()) => result = Ok(()),
                Err(error) if result.is_err() => result = Err(error.into()),
                Err(_) => {}
            }
        }
        result
    }

    fn route_app(&mut self, id: &str, device_id: Option<&str>) -> Result<(), AudioError> {
        let device = device_id.map(|id| self.find_device(id, Flow::Output).map(|d| d.id.clone())).transpose()?;
        let router = self.router.as_ref().ok_or(AudioError::RoutingUnsupported)?;
        if !self.apps.contains_key(id) {
            return Err(AudioError::AppNotFound);
        }
        if id == SYSTEM_SOUNDS_ID {
            return Err(AudioError::BadRequest("System sounds always use the default output.".into()));
        }

        let mut routed = None;
        let mut failure = None;
        for pid in pids_of(&self.sessions, id) {
            match router.set_route(pid, Flow::Output, device.as_deref()) {
                Ok(()) => routed = Some(pid),
                Err(error) => failure = Some(error),
            }
        }
        let Some(pid) = routed else {
            return Err(match failure {
                Some(error) if error.code() == E_ACCESSDENIED => AudioError::AccessDenied,
                Some(error) => AudioError::RoutingFailed(error.message()),
                None => AudioError::AppNotFound,
            });
        };

        // Windows can accept a route and then not keep it.
        let stored = router.route(pid, Flow::Output)?;
        self.refresh_routes();
        let same = match (&stored, &device) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            (None, None) => true,
            _ => false,
        };
        if same { Ok(()) } else { Err(AudioError::RoutingFailed("Windows did not keep the new route.".into())) }
    }

    fn find_device(&self, id: &str, flow: Flow) -> Result<&Device, AudioError> {
        self.device_list
            .iter()
            .find(|device| device.flow == flow && device.id.eq_ignore_ascii_case(id))
            .ok_or(AudioError::DeviceNotFound)
    }

    // ---- Changes made on the PC ----

    fn handle_os_events(&mut self, events: &mut Vec<OsEvent>) {
        let mut rescan = false;
        for event in events.drain(..) {
            match event {
                // One plug or switch raises many of these. Scan once.
                OsEvent::DevicesChanged => rescan = true,
                OsEvent::EndpointLevel { flow, device_id, level } => {
                    let endpoint = match flow {
                        Flow::Output => &mut self.output,
                        Flow::Input => &mut self.input,
                    };
                    if let Some(endpoint) = endpoint.as_mut().filter(|e| e.device_id == device_id) {
                        endpoint.level = level;
                    }
                }
                OsEvent::SessionCreated { device_id, session } => {
                    self.add_session(session.0, &device_id);
                    self.refresh_routes();
                }
                OsEvent::SessionLevel { key, level } => {
                    if let Some(session) = self.sessions.get_mut(&key) {
                        session.level = level;
                    }
                }
                OsEvent::SessionActive { key, active } => {
                    if let Some(session) = self.sessions.get_mut(&key) {
                        session.active = active;
                    }
                }
                OsEvent::SessionEnded { key } => {
                    self.sessions.remove(&key);
                }
                OsEvent::SessionDisconnected { key } => {
                    if let Some(session) = self.sessions.remove(&key) {
                        // The scan opens it again and finds what is still there.
                        self.watches.remove(&session.device_id);
                        rescan = true;
                    }
                }
            }
        }
        if rescan && let Err(error) = self.scan_devices() {
            tracing::warn!(%error, "device scan failed");
        }
        self.forget_unused();
    }

    /// Brings devices, defaults and session watches in line with Windows.
    fn scan_devices(&mut self) -> Result<(), AudioError> {
        self.device_list = self.devices.list()?;
        self.defaults =
            Defaults { output: self.devices.default_id(Flow::Output), input: self.devices.default_id(Flow::Input) };

        for flow in [Flow::Output, Flow::Input] {
            let wanted = self.defaults.get(flow).map(str::to_owned);
            let current = match flow {
                Flow::Output => &mut self.output,
                Flow::Input => &mut self.input,
            };
            if current.as_ref().map(|e| &e.device_id) != wanted.as_ref() {
                *current = wanted.and_then(|id| {
                    let device = self.devices.get(&id).ok()?;
                    Endpoint::open(&device, &id, flow, self.os_tx.clone())
                        .inspect_err(|error| tracing::warn!(%error, "cannot control the default device"))
                        .ok()
                });
            }
        }

        let outputs: Vec<String> =
            self.device_list.iter().filter(|d| d.flow == Flow::Output).map(|d| d.id.clone()).collect();
        self.watches.retain(|id, _| outputs.contains(id));
        self.sessions.retain(|_, session| outputs.contains(&session.device_id));
        self.scan_spatial();
        for id in outputs {
            if self.watches.contains_key(&id) {
                continue;
            }
            let opened = self.devices.get(&id).and_then(|device| SessionWatch::open(&device, &id, self.os_tx.clone()));
            match opened {
                Ok((watch, existing)) => {
                    self.watches.insert(id.clone(), watch);
                    for session in existing {
                        self.add_session(session, &id);
                    }
                }
                Err(error) => tracing::warn!(%error, device = id, "cannot watch this device"),
            }
        }
        self.forget_unused();
        Ok(())
    }

    fn scan_spatial(&mut self) {
        self.spatial.retain(|id, _| self.device_list.iter().any(|d| &d.id == id));
        for device in self.device_list.iter_mut().filter(|d| d.flow == Flow::Output) {
            if !self.spatial.contains_key(&device.id) {
                match SpatialWatch::open(&device.id, self.os_tx.clone()) {
                    Ok(watch) => drop(self.spatial.insert(device.id.clone(), watch)),
                    Err(error) => tracing::debug!(%error, device = device.id, "no spatial sound for this device"),
                }
            }
            device.spatial = self.spatial.get(&device.id).and_then(SpatialWatch::read);
        }
    }

    fn add_session(&mut self, control: IAudioSessionControl, device_id: &str) {
        if let Err(error) = self.try_add_session(control, device_id) {
            // Normal for a program that quits while it is being added.
            tracing::debug!(%error, "skipped a session");
        }
    }

    fn try_add_session(&mut self, control: IAudioSessionControl, device_id: &str) -> windows_core::Result<()> {
        let control: IAudioSessionControl2 = control.cast()?;
        let Some(identity) = identify(&control)? else { return Ok(()) };
        // A session created during a scan is both listed and announced.
        if self.sessions.values().any(|s| s.instance == identity.instance && s.device_id == device_id) {
            return Ok(());
        }
        let app_id = match identity.pid {
            None => {
                self.apps
                    .entry(SYSTEM_SOUNDS_ID.to_owned())
                    .or_insert_with(|| AppInfo::new("System sounds".to_owned(), None));
                SYSTEM_SOUNDS_ID.to_owned()
            }
            Some(pid) => self.app_for(pid),
        };
        let key = self.next_key;
        self.next_key += 1;
        let session = Session::open(control, identity, app_id, device_id.to_owned(), key, self.os_tx.clone())?;
        self.sessions.insert(key, session);
        Ok(())
    }

    /// The strip a process belongs to. All processes of one program share it.
    fn app_for(&mut self, pid: u32) -> String {
        let process = self.processes.entry(pid).or_insert_with(|| Process::open(pid).ok());
        let found = process.as_ref().and_then(|process| Some((process, process.path().ok()?)));
        let Some((process, path)) = found else {
            let id = format!("pid-{pid}");
            self.apps.entry(id.clone()).or_insert_with(|| AppInfo::new(format!("Unknown app ({pid})"), None));
            return id;
        };
        let id = process::app_id(&path);
        self.apps.entry(id.clone()).or_insert_with(|| {
            AppInfo::new(process::display_name(&path), Some(Program { store_id: process.store_id(), path }))
        });
        id
    }

    fn housekeeping(&mut self) {
        let processes = &self.processes;
        self.sessions.retain(|_, session| {
            let process = session.pid.and_then(|pid| processes.get(&pid)).and_then(Option::as_ref);
            !process.is_some_and(Process::has_exited)
        });
        self.forget_unused();
        self.refresh_routes();
    }

    fn forget_unused(&mut self) {
        self.apps.retain(|id, _| self.sessions.values().any(|s| &s.app_id == id));
        self.processes.retain(|pid, _| self.sessions.values().any(|s| s.pid == Some(*pid)));
    }

    fn refresh_routes(&mut self) {
        let Some(router) = &self.router else { return };
        for (id, app) in &mut self.apps {
            // Windows stores routes per program, so any one process will do.
            let route = pids_of(&self.sessions, id).find_map(|pid| router.route(pid, Flow::Output).ok());
            if let Some(route) = route {
                // Use the spelling clients see in the device list.
                app.route = route.map(|id| {
                    self.device_list.iter().find(|d| d.id.eq_ignore_ascii_case(&id)).map_or(id, |d| d.id.clone())
                });
            }
        }
    }

    // ---- Telling clients ----

    fn state(&self) -> MixerState {
        let mut apps: Vec<App> = self
            .apps
            .iter()
            .filter_map(|(id, info)| {
                let device = info.route.as_deref().or(self.defaults.output.as_deref());
                let sessions = || self.sessions.values().filter(|s| &s.app_id == id);
                Some(App {
                    id: id.clone(),
                    name: info.name.clone(),
                    level: shown_level(sessions().map(|s| (s.active, Some(&*s.device_id) == device, s.level)))?,
                    active: sessions().any(|s| s.active),
                    route: info.route.clone(),
                    icon_rev: info.icon_rev.clone(),
                    program: info.program.clone(),
                })
            })
            .collect();
        apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
        MixerState {
            master: self.output.as_ref().map(|e| e.level),
            mic: self.input.as_ref().map(|e| e.level),
            defaults: self.defaults.clone(),
            devices: self.device_list.clone(),
            apps,
        }
    }

    fn publish(&mut self, channels: &Channels, progress: &mut Progress, origin: Option<Origin>) {
        let state = self.state();
        for change in diff(&self.published, &state) {
            progress.seq += 1;
            // No receivers is fine: the next client starts from a snapshot.
            let _ = channels.events.send(Arc::new(Event { change, seq: progress.seq, origin: origin.clone() }));
        }
        self.published = state;
    }

    fn read_peaks(&self) -> Peaks {
        let endpoint_peak = |endpoint: &Option<Endpoint>| endpoint.as_ref().map_or(0.0, |e| tidy_peak(e.peak()));
        let mut apps = BTreeMap::new();
        for session in self.sessions.values().filter(|s| s.active) {
            let peak = tidy_peak(session.peak());
            if peak > 0.0 {
                let loudest = apps.entry(session.app_id.clone()).or_insert(0.0_f32);
                *loudest = loudest.max(peak);
            }
        }
        Peaks { master: endpoint_peak(&self.output), mic: endpoint_peak(&self.input), apps }
    }
}

fn pids_of<'a>(sessions: &'a BTreeMap<u64, Session>, app_id: &'a str) -> impl Iterator<Item = u32> + 'a {
    let mut seen = Vec::new();
    sessions.values().filter(move |s| s.app_id == app_id).filter_map(|s| s.pid).filter(move |pid| {
        let new = !seen.contains(pid);
        seen.push(*pid);
        new
    })
}

/// An app can have several sessions with different volumes, but its strip has
/// one fader. Prefer a session that is playing, then one on the device the app
/// uses. Input is `(playing, on that device, level)`.
fn shown_level(sessions: impl Iterator<Item = (bool, bool, Level)>) -> Option<Level> {
    // `max_by_key` keeps the last of equals: the newest session.
    sessions.max_by_key(|(active, on_device, _)| (*active, *on_device)).map(|(_, _, level)| level)
}

fn check_volume(volume: Option<f32>) -> Result<Option<f32>, AudioError> {
    match volume {
        Some(v) if !v.is_finite() => Err(AudioError::BadRequest("Volume must be a number from 0 to 1.".into())),
        volume => Ok(volume.map(|v| v.clamp(0.0, 1.0))),
    }
}

/// Rounds to three decimals to keep meter messages short, and drops silence.
fn tidy_peak(peak: f32) -> f32 {
    if peak < SILENCE { 0.0 } else { (peak * 1000.0).round() / 1000.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(volume: f32) -> Level {
        Level { volume, muted: false }
    }

    #[test]
    fn strip_shows_the_playing_session_first() {
        let sessions = [(false, true, level(0.1)), (true, false, level(0.2)), (false, false, level(0.3))];
        assert_eq!(shown_level(sessions.into_iter()), Some(level(0.2)));
    }

    #[test]
    fn strip_falls_back_to_the_session_on_the_apps_device() {
        let sessions = [(false, true, level(0.1)), (false, false, level(0.3))];
        assert_eq!(shown_level(sessions.into_iter()), Some(level(0.1)));
        assert_eq!(shown_level(std::iter::empty()), None);
    }

    #[test]
    fn volumes_are_clamped_and_nonsense_is_refused() {
        assert_eq!(check_volume(Some(1.5)).unwrap(), Some(1.0));
        assert_eq!(check_volume(Some(-1.0)).unwrap(), Some(0.0));
        assert_eq!(check_volume(None).unwrap(), None);
        assert!(check_volume(Some(f32::NAN)).is_err());
    }

    #[test]
    fn silence_is_exactly_zero() {
        assert_eq!(tidy_peak(0.0001), 0.0);
        assert_eq!(tidy_peak(0.123_456), 0.123);
    }
}
