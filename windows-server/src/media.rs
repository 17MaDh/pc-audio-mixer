//! What is playing on the PC, and play, pause, next and previous. Uses the
//! same Windows service as the media buttons in Quick Settings.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{sleep, timeout};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
use windows_core::HSTRING;

use crate::audio::process::{app_id, fingerprint};
use crate::model::Failure;

/// A player that hangs must not hold up the others.
const PATIENCE: Duration = Duration::from_secs(2);
/// A new track raises several events within a few milliseconds.
const SETTLE: Duration = Duration::from_millis(40);
const RETRY: Duration = Duration::from_secs(10);
/// Covers are far smaller. This only guards against nonsense.
const MAX_ART: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub id: String,
    /// The program, such as "Spotify".
    pub name: String,
    /// Empty when the program does not say.
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// Names the cover picture. `None` when there is none.
    pub art: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Art {
    pub kind: String,
    pub bytes: Vec<u8>,
}

/// Every player, the one Windows itself would control first.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Playing {
    pub players: Vec<Player>,
    art: HashMap<String, Arc<Art>>,
}

impl Playing {
    pub fn art(&self, id: &str) -> Option<Arc<Art>> {
        self.art.get(id).cloned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Play,
    Pause,
    Next,
    Previous,
}

struct Request {
    player: String,
    action: Action,
    reply: oneshot::Sender<Result<(), Failure>>,
}

/// A connection to the media thread, which stops when the last one is dropped.
#[derive(Clone)]
pub struct MediaHandle {
    playing: watch::Receiver<Arc<Playing>>,
    requests: mpsc::UnboundedSender<Request>,
}

impl MediaHandle {
    /// Never fails: without the Windows service there is simply no player.
    pub fn start() -> Self {
        let (requests, request_rx) = mpsc::unbounded_channel();
        let (playing_tx, playing) = watch::channel(Arc::default());
        let started = std::thread::Builder::new().name("media".into()).spawn(move || run(request_rx, playing_tx));
        if let Err(error) = started {
            tracing::error!(%error, "cannot control media");
        }
        Self { playing, requests }
    }

    pub fn watch(&self) -> watch::Receiver<Arc<Playing>> {
        self.playing.clone()
    }

    pub async fn send(&self, player: String, action: Action) -> Result<(), Failure> {
        let (reply, answer) = oneshot::channel();
        let sent = self.requests.send(Request { player, action, reply });
        sent.map_err(|_| gone())?;
        answer.await.map_err(|_| gone())?
    }
}

fn gone() -> Failure {
    Failure::new("PLAYER_NOT_FOUND", "That player has closed.")
}

fn run(mut requests: mpsc::UnboundedReceiver<Request>, playing: watch::Sender<Arc<Playing>>) {
    // SAFETY: first COM call on this thread, balanced below.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return;
    }
    match tokio::runtime::Builder::new_current_thread().enable_time().build() {
        Ok(runtime) => runtime.block_on(async {
            while let Err(error) = follow(&mut requests, &playing).await {
                tracing::warn!(%error, "media control stopped, trying again");
                playing.send_replace(Arc::default());
                sleep(RETRY).await;
            }
        }),
        Err(error) => tracing::error!(%error, "cannot control media"),
    }
    // SAFETY: balances the call above. Every COM object is gone by now.
    unsafe { CoUninitialize() };
}

enum Signal {
    /// A player came, went, or became the one Windows controls.
    Players,
    /// Something about a player changed.
    Contents,
}

/// Returns once every `MediaHandle` is gone.
async fn follow(
    requests: &mut mpsc::UnboundedReceiver<Request>,
    playing: &watch::Sender<Arc<Playing>>,
) -> windows_core::Result<()> {
    let manager = Manager::RequestAsync()?.await?;
    let (tx, mut signals) = mpsc::unbounded_channel();
    let _events = ManagerEvents::register(&manager, &tx)?;
    let mut names = HashMap::new();
    let mut watched = watch_all(&manager, &tx, &mut names)?;
    publish(&watched, playing).await;

    loop {
        tokio::select! {
            request = requests.recv() => {
                let Some(request) = request else { return Ok(()) };
                let result = match watched.iter().find(|player| player.id == request.player) {
                    Some(player) => player.act(request.action).await,
                    None => Err(gone()),
                };
                let _ = request.reply.send(result);
            }
            signal = signals.recv() => {
                let mut again = matches!(signal, Some(Signal::Players));
                sleep(SETTLE).await;
                while let Ok(signal) = signals.try_recv() {
                    again |= matches!(signal, Signal::Players);
                }
                if again {
                    watched = watch_all(&manager, &tx, &mut names)?;
                }
                publish(&watched, playing).await;
            }
        }
    }
}

struct ManagerEvents {
    manager: Manager,
    sessions: i64,
    current: i64,
}

impl ManagerEvents {
    fn register(manager: &Manager, tx: &mpsc::UnboundedSender<Signal>) -> windows_core::Result<Self> {
        let (a, b) = (tx.clone(), tx.clone());
        let sessions = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = a.send(Signal::Players);
            Ok(())
        }))?;
        let current = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = b.send(Signal::Players);
            Ok(())
        }))?;
        Ok(Self { manager: manager.clone(), sessions, current })
    }
}

impl Drop for ManagerEvents {
    fn drop(&mut self) {
        let _ = self.manager.RemoveSessionsChanged(self.sessions);
        let _ = self.manager.RemoveCurrentSessionChanged(self.current);
    }
}

/// One player, reporting its changes until dropped.
struct Watched {
    id: String,
    name: String,
    session: Session,
    properties: i64,
    playback: i64,
}

impl Drop for Watched {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.properties);
        let _ = self.session.RemovePlaybackInfoChanged(self.playback);
    }
}

fn watch_all(
    manager: &Manager,
    tx: &mpsc::UnboundedSender<Signal>,
    names: &mut HashMap<String, String>,
) -> windows_core::Result<Vec<Watched>> {
    let current = manager.GetCurrentSession().and_then(|session| session.SourceAppUserModelId()).ok();
    let mut watched: Vec<Watched> = Vec::new();
    for session in manager.GetSessions()? {
        // One that closes meanwhile is announced again.
        let Ok(source) = session.SourceAppUserModelId() else { continue };
        let first =
            current.as_ref() == Some(&source) && !watched.iter().any(|w| w.id == app_id(&source.to_string_lossy()));
        let source = source.to_string_lossy();
        let (a, b) = (tx.clone(), tx.clone());
        let properties = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = a.send(Signal::Contents);
            Ok(())
        }));
        let playback = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = b.send(Signal::Contents);
            Ok(())
        }));
        let (Ok(properties), Ok(playback)) = (properties, playback) else { continue };
        let base = app_id(&source);
        // One program can have several players.
        let twins = watched.iter().filter(|other| other.id.starts_with(&base)).count();
        let id = if twins == 0 { base } else { format!("{base}-{twins}") };
        let name = names.entry(source).or_insert_with_key(|source| name_of(source)).clone();
        let player = Watched { id, name, session, properties, playback };
        watched.insert(if first { 0 } else { watched.len() }, player);
    }
    Ok(watched)
}

/// The name in the Start menu, or what can be read from the ID itself.
fn name_of(source: &str) -> String {
    let item = HSTRING::from(format!(r"shell:AppsFolder\{source}"));
    // SAFETY: COM is running on this thread. The text is copied, then freed.
    let known = unsafe {
        SHCreateItemFromParsingName::<_, _, IShellItem>(&item, None)
            .and_then(|item| item.GetDisplayName(SIGDN_NORMALDISPLAY))
            .ok()
            .and_then(|text| {
                let name = text.to_string().ok();
                CoTaskMemFree(Some(text.0.cast()));
                name
            })
    };
    known.filter(|name| !name.is_empty()).unwrap_or_else(|| readable(source))
}

/// "Spotify.exe" becomes "Spotify", and `C:\Apps\Player.exe` becomes "Player".
fn readable(source: &str) -> String {
    let file = source.rsplit(['\\', '/']).next().unwrap_or(source);
    let is_program = file.len() > 4 && file.to_lowercase().ends_with(".exe");
    if is_program { file[..file.len() - 4].to_owned() } else { file.to_owned() }
}

async fn publish(watched: &[Watched], playing: &watch::Sender<Arc<Playing>>) {
    let mut now = Playing::default();
    for player in watched {
        let before = playing.borrow().players.iter().find(|p| p.id == player.id).cloned();
        let Some((player, art)) = player.read(before).await else { continue };
        if let (Some(id), Some(art)) = (&player.art, art) {
            now.art.insert(id.clone(), art);
        } else if let Some(id) = &player.art {
            now.art.extend(playing.borrow().art(id).map(|art| (id.clone(), art)));
        }
        now.players.push(player);
    }
    playing.send_if_modified(|current| {
        let changed = **current != now;
        if changed {
            *current = Arc::new(now);
        }
        changed
    });
}

impl Watched {
    /// `None` when there is nothing to control. A player that does not answer
    /// keeps what was known about it.
    async fn read(&self, before: Option<Player>) -> Option<(Player, Option<Arc<Art>>)> {
        let info = self.session.GetPlaybackInfo().ok()?;
        let status = info.PlaybackStatus().ok()?;
        if status == Status::Closed {
            return None;
        }
        let controls = info.Controls().ok()?;
        let can = |answer: windows_core::Result<bool>| answer.unwrap_or(false);
        let playing = status == Status::Playing;
        let toggle = can(controls.IsPlayPauseToggleEnabled());
        let mut player = before.unwrap_or_else(|| Player {
            id: self.id.clone(),
            name: self.name.clone(),
            title: String::new(),
            artist: String::new(),
            playing,
            can_play_pause: false,
            can_next: false,
            can_previous: false,
            art: None,
        });
        player.playing = playing;
        player.can_play_pause =
            toggle || can(if playing { controls.IsPauseEnabled() } else { controls.IsPlayEnabled() });
        player.can_next = can(controls.IsNextEnabled());
        player.can_previous = can(controls.IsPreviousEnabled());

        let properties = match self.session.TryGetMediaPropertiesAsync() {
            Ok(asked) => timeout(PATIENCE, asked.into_future()).await.ok().and_then(Result::ok),
            Err(_) => None,
        };
        let Some(properties) = properties else { return Some((player, None)) };
        player.title = text(properties.Title());
        player.artist = text(properties.Artist());
        if player.artist.is_empty() {
            player.artist = text(properties.AlbumArtist());
        }
        let art = timeout(PATIENCE, read_art(&properties)).await.ok().and_then(Result::ok).map(Arc::new);
        player.art = art.as_ref().map(|art| fingerprint(art.bytes.iter().copied()));
        Some((player, art))
    }

    async fn act(&self, action: Action) -> Result<(), Failure> {
        let refused = || Failure::new("MEDIA_REFUSED", format!("{} did not accept that.", self.name));
        let toggles = self
            .session
            .GetPlaybackInfo()
            .and_then(|info| info.Controls())
            .map(|controls| match action {
                Action::Play => !controls.IsPlayEnabled().unwrap_or(false),
                Action::Pause => !controls.IsPauseEnabled().unwrap_or(false),
                _ => false,
            })
            .unwrap_or(false);
        let asked = match action {
            // Some players offer one button for both.
            Action::Play | Action::Pause if toggles => self.session.TryTogglePlayPauseAsync(),
            Action::Play => self.session.TryPlayAsync(),
            Action::Pause => self.session.TryPauseAsync(),
            Action::Next => self.session.TrySkipNextAsync(),
            Action::Previous => self.session.TrySkipPreviousAsync(),
        };
        let asked = asked.map_err(|_| refused())?;
        match timeout(PATIENCE, asked.into_future()).await {
            Ok(Ok(true)) => Ok(()),
            _ => Err(refused()),
        }
    }
}

fn text(value: windows_core::Result<HSTRING>) -> String {
    value.map(|text| text.to_string_lossy().trim().to_owned()).unwrap_or_default()
}

async fn read_art(properties: &Properties) -> windows_core::Result<Art> {
    let stream = properties.Thumbnail()?.OpenReadAsync()?.await?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_ART {
        return Err(windows_core::Error::empty());
    }
    let size = size as u32;
    let buffer = stream.ReadAsync(&Buffer::Create(size)?, size, InputStreamOptions::ReadAhead)?.await?;
    let mut bytes = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
    Ok(Art { kind: stream.ContentType()?.to_string_lossy(), bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_readable_without_the_start_menu() {
        assert_eq!(readable("Spotify.exe"), "Spotify");
        assert_eq!(readable(r"C:\Apps\My Player.EXE"), "My Player");
        assert_eq!(readable("Chrome"), "Chrome");
        assert_eq!(readable(".exe"), ".exe");
    }
}
