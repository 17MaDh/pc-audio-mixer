//! Event sinks that Windows calls on its own threads.
//!
//! These only post a message. Calling WASAPI, blocking, or releasing an audio
//! object from inside a callback can deadlock, so the engine thread does all
//! of that.

use std::sync::LazyLock;

use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateActive,
    AudioSessionStateExpired, DEVICE_STATE, EDataFlow, ERole, IAudioSessionControl, IAudioSessionEvents,
    IAudioSessionEvents_Impl, IAudioSessionNotification, IAudioSessionNotification_Impl, IMMNotificationClient,
    IMMNotificationClient_Impl,
};
use windows_core::{BOOL, GUID, PCWSTR, Ref, Result, implement};

use crate::model::{Flow, Level};

/// Marks volume changes made by this process, so their echo can be ignored.
/// Random, so changes made by a second copy of the program still count as news.
pub static ENGINE_CONTEXT: LazyLock<GUID> = LazyLock::new(|| GUID::new().expect("Windows can always make a GUID"));

pub enum OsEvent {
    /// A device appeared, vanished, was renamed, or became the default.
    DevicesChanged,
    EndpointLevel {
        flow: Flow,
        device_id: String,
        level: Level,
    },
    SessionCreated {
        device_id: String,
        session: SentSession,
    },
    SessionLevel {
        key: u64,
        level: Level,
    },
    SessionActive {
        key: u64,
        active: bool,
    },
    SessionEnded {
        key: u64,
    },
    /// Windows cut the session off, usually because its device changed format.
    /// It may live on without ever being announced again.
    SessionDisconnected {
        key: u64,
    },
}

/// Carries a new session from the callback thread to the engine thread.
pub struct SentSession(pub IAudioSessionControl);

// SAFETY: WASAPI session objects are free-threaded, and both the callback
// thread and the engine thread are in the process's multithreaded apartment.
unsafe impl Send for SentSession {}

type Sender = UnboundedSender<OsEvent>;

/// The engine being gone is fine: there is nobody left to tell.
fn post(tx: &Sender, event: OsEvent) -> Result<()> {
    let _ = tx.send(event);
    Ok(())
}

fn is_ours(context: *const GUID) -> bool {
    // SAFETY: Windows passes null or a GUID that is valid during the callback.
    unsafe { context.as_ref() == Some(&*ENGINE_CONTEXT) }
}

#[implement(IMMNotificationClient)]
pub struct DeviceSink(pub Sender);

impl IMMNotificationClient_Impl for DeviceSink_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        post(&self.0, OsEvent::DevicesChanged)
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        post(&self.0, OsEvent::DevicesChanged)
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        post(&self.0, OsEvent::DevicesChanged)
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        post(&self.0, OsEvent::DevicesChanged)
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        // Fires for many unrelated properties. Only a rename matters.
        if *key == PKEY_Device_FriendlyName {
            post(&self.0, OsEvent::DevicesChanged)?;
        }
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
pub struct EndpointSink {
    pub tx: Sender,
    pub flow: Flow,
    pub device_id: String,
}

impl IAudioEndpointVolumeCallback_Impl for EndpointSink_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        // SAFETY: Windows passes a struct that is valid during the callback.
        let Some(data) = (unsafe { data.as_ref() }) else { return Ok(()) };
        if is_ours(&data.guidEventContext) {
            return Ok(());
        }
        post(
            &self.tx,
            OsEvent::EndpointLevel {
                flow: self.flow,
                device_id: self.device_id.clone(),
                level: Level { volume: data.fMasterVolume, muted: data.bMuted.as_bool() },
            },
        )
    }
}

#[implement(IAudioSessionNotification)]
pub struct SessionCreatedSink {
    pub tx: Sender,
    pub device_id: String,
}

impl IAudioSessionNotification_Impl for SessionCreatedSink_Impl {
    fn OnSessionCreated(&self, session: Ref<IAudioSessionControl>) -> Result<()> {
        let session = SentSession(session.ok()?.clone());
        post(&self.tx, OsEvent::SessionCreated { device_id: self.device_id.clone(), session })
    }
}

#[implement(IAudioSessionEvents)]
pub struct SessionSink {
    pub tx: Sender,
    pub key: u64,
}

impl IAudioSessionEvents_Impl for SessionSink_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, volume: f32, muted: BOOL, context: *const GUID) -> Result<()> {
        if is_ours(context) {
            return Ok(());
        }
        let level = Level { volume, muted: muted.as_bool() };
        post(&self.tx, OsEvent::SessionLevel { key: self.key, level })
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, state: AudioSessionState) -> Result<()> {
        post(
            &self.tx,
            if state == AudioSessionStateExpired {
                OsEvent::SessionEnded { key: self.key }
            } else {
                OsEvent::SessionActive { key: self.key, active: state == AudioSessionStateActive }
            },
        )
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        post(&self.tx, OsEvent::SessionDisconnected { key: self.key })
    }
}
