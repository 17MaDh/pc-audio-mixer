//! Audio sessions: one per program per device it plays to.

use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionEvents, IAudioSessionManager2, IAudioSessionNotification, IMMDevice, ISimpleAudioVolume,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows_core::{Interface, Result};

use super::callbacks::{ENGINE_CONTEXT, OsEvent, SessionCreatedSink, SessionSink};
use super::devices::take_string;
use crate::model::Level;

/// Reports new sessions on one output device.
pub struct SessionWatch {
    manager: IAudioSessionManager2,
    sink: IAudioSessionNotification,
}

impl SessionWatch {
    /// Starts watching, and returns the sessions that already exist.
    pub fn open(
        device: &IMMDevice,
        device_id: &str,
        tx: UnboundedSender<OsEvent>,
    ) -> Result<(Self, Vec<IAudioSessionControl>)> {
        let sink = SessionCreatedSink { tx, device_id: device_id.to_owned() }.into();
        // SAFETY: plain COM calls on live objects. `drop` unregisters `sink`.
        unsafe {
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            manager.RegisterSessionNotification(&sink)?;
            let watch = Self { manager, sink };
            // Windows sends no notifications until the sessions have been
            // enumerated once, so this must come after registering.
            let list = watch.manager.GetSessionEnumerator()?;
            let existing = (0..list.GetCount()?).filter_map(|index| list.GetSession(index).ok()).collect();
            Ok((watch, existing))
        }
    }
}

impl Drop for SessionWatch {
    fn drop(&mut self) {
        // SAFETY: `sink` was registered in `open`.
        unsafe {
            let _ = self.manager.UnregisterSessionNotification(&self.sink);
        }
    }
}

pub struct Session {
    pub app_id: String,
    pub device_id: String,
    /// `None` for Windows' own notification sounds.
    pub pid: Option<u32>,
    pub instance: String,
    pub level: Level,
    pub active: bool,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
    sink: IAudioSessionEvents,
}

/// What is needed to decide whether, and under which app, to keep a session.
pub struct Identity {
    pub pid: Option<u32>,
    pub instance: String,
}

/// `None` for a session that has already ended.
pub fn identify(control: &IAudioSessionControl2) -> Result<Option<Identity>> {
    // SAFETY: plain COM calls on a live object.
    unsafe {
        if control.GetState()? == AudioSessionStateExpired {
            return Ok(None);
        }
        let system = control.IsSystemSoundsSession() == S_OK;
        let pid = if system { None } else { Some(control.GetProcessId()?) };
        Ok(Some(Identity { pid, instance: take_string(control.GetSessionInstanceIdentifier()?) }))
    }
}

impl Session {
    pub fn open(
        control: IAudioSessionControl2,
        identity: Identity,
        app_id: String,
        device_id: String,
        key: u64,
        tx: UnboundedSender<OsEvent>,
    ) -> Result<Self> {
        let volume: ISimpleAudioVolume = control.cast()?;
        // Undocumented but long-standing: a session also has its own meter.
        let meter = control.cast()?;
        let sink = SessionSink { tx, key }.into();
        // SAFETY: plain COM calls on live objects. `drop` unregisters `sink`.
        unsafe {
            // Register before reading, so no change slips in between.
            control.RegisterAudioSessionNotification(&sink)?;
            let mut session = Self {
                app_id,
                device_id,
                pid: identity.pid,
                instance: identity.instance,
                level: Level { volume: 1.0, muted: false },
                active: false,
                control,
                volume,
                meter,
                sink,
            };
            session.level =
                Level { volume: session.volume.GetMasterVolume()?, muted: session.volume.GetMute()?.as_bool() };
            session.active = session.control.GetState()? == AudioSessionStateActive;
            Ok(session)
        }
    }

    pub fn set(&mut self, volume: Option<f32>, muted: Option<bool>) -> Result<()> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            if let Some(volume) = volume {
                self.volume.SetMasterVolume(volume, &*ENGINE_CONTEXT)?;
                self.level.volume = volume;
            }
            if let Some(muted) = muted {
                self.volume.SetMute(muted, &*ENGINE_CONTEXT)?;
                self.level.muted = muted;
            }
        }
        Ok(())
    }

    pub fn peak(&self) -> f32 {
        // SAFETY: plain COM call on a live object.
        unsafe { self.meter.GetPeakValue().unwrap_or(0.0) }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: `sink` was registered in `open`.
        unsafe {
            let _ = self.control.UnregisterAudioSessionNotification(&self.sink);
        }
    }
}
