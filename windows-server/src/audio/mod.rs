//! Windows audio control. [`AudioHandle`] is the only way in, and it is safe
//! to use from any thread. No COM type appears outside this module.

mod callbacks;
mod devices;
mod engine;
pub mod policy;
pub mod process;
mod sessions;
mod spatial;

use std::sync::Arc;

use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::model::{Command, Event, Failure, Origin, Peaks, Snapshot};
use engine::{Channels, Request};

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("{0}")]
    BadRequest(String),
    #[error("That app is no longer playing audio.")]
    AppNotFound,
    #[error("That device is not connected.")]
    DeviceNotFound,
    #[error("This version of Windows does not support routing apps.")]
    RoutingUnsupported,
    #[error("Windows could not route this app: {0}")]
    RoutingFailed(String),
    #[error("{0}")]
    SpatialRefused(String),
    #[error("Windows does not allow changing this app.")]
    AccessDenied,
    #[error("{0}")]
    Internal(String),
}

impl AudioError {
    /// The `code` field of a protocol error message.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "BAD_REQUEST",
            Self::AppNotFound => "APP_NOT_FOUND",
            Self::DeviceNotFound => "DEVICE_NOT_FOUND",
            Self::RoutingUnsupported => "ROUTING_UNSUPPORTED",
            Self::RoutingFailed(_) => "ROUTING_FAILED",
            Self::SpatialRefused(_) => "SPATIAL_REFUSED",
            Self::AccessDenied => "ACCESS_DENIED",
            Self::Internal(_) => "INTERNAL",
        }
    }
}

impl From<windows_core::Error> for AudioError {
    fn from(error: windows_core::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<AudioError> for Failure {
    fn from(error: AudioError) -> Self {
        if let AudioError::Internal(detail) = &error {
            tracing::warn!(detail, "a command failed");
        }
        Self::new(error.code(), error.to_string())
    }
}

/// A connection to the audio thread. Cheap to clone. The thread stops when the
/// last clone is dropped.
#[derive(Clone)]
pub struct AudioHandle {
    requests: mpsc::UnboundedSender<Request>,
    events: broadcast::WeakSender<Arc<Event>>,
    peaks: watch::Receiver<Peaks>,
}

/// Live meter frames. Meters are read only while at least one of these exists.
pub struct Meters {
    pub frames: watch::Receiver<Peaks>,
    requests: mpsc::UnboundedSender<Request>,
}

impl Drop for Meters {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::MetersOff);
    }
}

impl AudioHandle {
    /// Starts the audio thread and waits until it is ready.
    pub fn start() -> Result<Self, AudioError> {
        let (requests, request_rx) = mpsc::unbounded_channel();
        let (events, _) = broadcast::channel(256);
        let (peaks_tx, peaks) = watch::channel(Peaks::default());
        let handle = Self { requests, events: events.downgrade(), peaks };

        let channels = Channels { requests: request_rx, events, peaks: peaks_tx };
        let (ready_tx, ready) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("audio-com".into())
            .spawn(move || engine::run(channels, ready_tx))
            .map_err(|error| AudioError::Internal(error.to_string()))?;
        ready.recv().map_err(|_| stopped())??;
        Ok(handle)
    }

    /// Subscribes to changes and returns the state they apply to. Events with
    /// a `seq` at or below the snapshot's are already part of it.
    pub async fn watch(&self) -> Result<(Snapshot, broadcast::Receiver<Arc<Event>>), AudioError> {
        // Subscribe first, or a change could fall between the two.
        let events = self.events()?;
        Ok((self.snapshot().await?, events))
    }

    /// Changes from now on.
    pub fn events(&self) -> Result<broadcast::Receiver<Arc<Event>>, AudioError> {
        Ok(self.events.upgrade().ok_or_else(stopped)?.subscribe())
    }

    pub async fn snapshot(&self) -> Result<Snapshot, AudioError> {
        let (reply, answer) = oneshot::channel();
        self.requests.send(Request::Snapshot(reply)).map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())
    }

    /// Carries out a command and waits for the result.
    pub async fn send(&self, command: Command, origin: Option<Origin>) -> Result<(), AudioError> {
        let (reply, answer) = oneshot::channel();
        self.requests.send(Request::Command { command, origin, reply }).map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }

    pub fn meters(&self) -> Meters {
        let _ = self.requests.send(Request::MetersOn);
        Meters { frames: self.peaks.clone(), requests: self.requests.clone() }
    }
}

fn stopped() -> AudioError {
    AudioError::Internal("The audio engine is not running.".into())
}
