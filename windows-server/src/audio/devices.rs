//! Audio devices: listing them, finding the defaults, and controlling the
//! volume of the default output and microphone.

use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioMeterInformation,
};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient, MMDeviceEnumerator, eMultimedia,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows_core::{HSTRING, PWSTR, Result};

use super::callbacks::{DeviceSink, ENGINE_CONTEXT, EndpointSink, OsEvent};
use super::policy::data_flow;
use crate::model::{Device, Flow, Level};

/// Copies a string Windows allocated for us, then frees it.
pub fn take_string(raw: PWSTR) -> String {
    // SAFETY: callers pass a string just returned by a COM method, which makes
    // us its owner.
    unsafe {
        let text = String::from_utf16_lossy(raw.as_wide());
        CoTaskMemFree(Some(raw.0.cast()));
        text
    }
}

pub struct Devices {
    enumerator: IMMDeviceEnumerator,
    sink: IMMNotificationClient,
}

impl Devices {
    pub fn new(tx: UnboundedSender<OsEvent>) -> Result<Self> {
        let sink: IMMNotificationClient = DeviceSink(tx).into();
        // SAFETY: COM is initialised on this thread. `drop` unregisters `sink`.
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            enumerator.RegisterEndpointNotificationCallback(&sink)?;
            Ok(Self { enumerator, sink })
        }
    }

    /// Every connected, enabled device. The engine fills in `spatial`.
    pub fn list(&self) -> Result<Vec<Device>> {
        let mut devices = Vec::new();
        for flow in [Flow::Output, Flow::Input] {
            // SAFETY: plain COM calls on live objects.
            unsafe {
                let found = self.enumerator.EnumAudioEndpoints(data_flow(flow), DEVICE_STATE_ACTIVE)?;
                for index in 0..found.GetCount()? {
                    // A device unplugged mid-scan is skipped, not fatal.
                    let Ok(device) = found.Item(index) else { continue };
                    let Ok(id) = device.GetId().map(take_string) else { continue };
                    let name = friendly_name(&device).unwrap_or_else(|_| "Unknown device".to_owned());
                    devices.push(Device { id, name, flow, spatial: None });
                }
            }
        }
        Ok(devices)
    }

    /// `None` when there is no device of that kind.
    pub fn default_id(&self, flow: Flow) -> Option<String> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            let device = self.enumerator.GetDefaultAudioEndpoint(data_flow(flow), eMultimedia).ok()?;
            device.GetId().ok().map(take_string)
        }
    }

    pub fn get(&self, id: &str) -> Result<IMMDevice> {
        // SAFETY: plain COM call on a live object.
        unsafe { self.enumerator.GetDevice(&HSTRING::from(id)) }
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: `sink` was registered in `new`.
        unsafe {
            let _ = self.enumerator.UnregisterEndpointNotificationCallback(&self.sink);
        }
    }
}

fn friendly_name(device: &IMMDevice) -> Result<String> {
    // SAFETY: plain COM calls on live objects.
    unsafe { Ok(device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string()) }
}

/// Volume and meter of one device.
pub struct Endpoint {
    pub device_id: String,
    pub level: Level,
    volume: IAudioEndpointVolume,
    meter: IAudioMeterInformation,
    sink: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    pub fn open(device: &IMMDevice, device_id: &str, flow: Flow, tx: UnboundedSender<OsEvent>) -> Result<Self> {
        let sink = EndpointSink { tx, flow, device_id: device_id.to_owned() }.into();
        // SAFETY: plain COM calls on live objects. `drop` unregisters `sink`.
        unsafe {
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let meter = device.Activate(CLSCTX_ALL, None)?;
            // Register before reading, so no change slips in between.
            volume.RegisterControlChangeNotify(&sink)?;
            let mut endpoint = Self {
                device_id: device_id.to_owned(),
                level: Level { volume: 0.0, muted: false },
                volume,
                meter,
                sink,
            };
            endpoint.level = Level {
                volume: endpoint.volume.GetMasterVolumeLevelScalar()?,
                muted: endpoint.volume.GetMute()?.as_bool(),
            };
            Ok(endpoint)
        }
    }

    pub fn set(&mut self, volume: Option<f32>, muted: Option<bool>) -> Result<()> {
        // SAFETY: plain COM calls on live objects.
        unsafe {
            if let Some(volume) = volume {
                self.volume.SetMasterVolumeLevelScalar(volume, &*ENGINE_CONTEXT)?;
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

impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: `sink` was registered in `open`.
        unsafe {
            let _ = self.volume.UnregisterControlChangeNotify(&self.sink);
        }
    }
}
