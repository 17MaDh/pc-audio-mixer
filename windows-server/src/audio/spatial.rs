//! Spatial sound: Windows Sonic, Dolby Atmos and DTS, set per output device.

use tokio::sync::mpsc::UnboundedSender;
use windows::Foundation::TypedEventHandler;
use windows::Media::Audio::{SetDefaultSpatialAudioFormatStatus as Status, SpatialAudioDeviceConfiguration};
use windows_core::HSTRING;

use super::AudioError;
use super::callbacks::OsEvent;
use super::policy::device_id;
use crate::model::{Flow, Spatial, SpatialFormat};

/// What Windows reports when spatial sound is off.
const OFF: &str = "{00000000-0000-0000-0000-000000000000}";

struct Known {
    id: &'static str,
    name: &'static str,
    /// The program that sells and manages the licence.
    app: &'static str,
}

const DOLBY: &str = "Dolby Access";
const DTS: &str = "DTS Sound Unbound";

/// From `Windows.Media.Audio.SpatialAudioFormatSubtype`. Windows cannot list
/// its formats, only answer whether a device supports a given one.
const KNOWN: [Known; 7] = [
    Known { id: "{B53D940C-B846-4831-9F76-D102B9B725A0}", name: "Windows Sonic for Headphones", app: "Windows" },
    Known { id: "{1459AC38-3875-49BF-BB59-0FE80F4D395D}", name: "Dolby Atmos for Headphones", app: DOLBY },
    Known { id: "{4C81E564-C8EF-4AD9-9F2C-9EF995533790}", name: "Dolby Atmos for speakers", app: DOLBY },
    Known { id: "{A289735D-FA3E-4E35-9D7D-B6F896ACB2E7}", name: "Dolby Atmos for home theater", app: DOLBY },
    Known { id: "{4444ACB0-8DC0-4C2C-A0D8-2C76DB470F86}", name: "DTS Headphone:X", app: DTS },
    Known { id: "{ADAFD3C6-AC4C-404A-836A-9615E9060564}", name: "DTS:X Ultra", app: DTS },
    Known { id: "{10201B4A-3322-4967-BF40-2CAA9BAFCA44}", name: "DTS:X for home theater", app: DTS },
];

/// The spatial sound setting of one output device. Reports changes made on the
/// PC until dropped.
pub struct SpatialWatch {
    config: SpatialAudioDeviceConfiguration,
    token: i64,
}

impl SpatialWatch {
    pub fn open(device_id: &str, tx: UnboundedSender<OsEvent>) -> windows_core::Result<Self> {
        let id = HSTRING::from(device_id::wrap(device_id, Flow::Output));
        let config = SpatialAudioDeviceConfiguration::GetForDeviceId(&id)?;
        let token = config.ConfigurationChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(OsEvent::DevicesChanged);
            Ok(())
        }))?;
        Ok(Self { config, token })
    }

    /// `None` when the device has no spatial sound.
    pub fn read(&self) -> Option<Spatial> {
        if !self.config.IsSpatialAudioSupported().ok()? {
            return None;
        }
        let supported = |known: &&Known| self.config.IsSpatialAudioFormatSupported(&known.id.into()).unwrap_or(false);
        let formats: Vec<_> = KNOWN
            .iter()
            .filter(supported)
            .map(|known| SpatialFormat { id: known.id.to_owned(), name: known.name.to_owned() })
            .collect();
        let format = current(&String::from_utf16_lossy(&self.config.DefaultSpatialAudioFormat().ok()?));
        (!formats.is_empty()).then_some(Spatial { format, formats })
    }

    /// Switches the format, or turns spatial sound off with `None`. Holds up
    /// the audio thread for about 50 ms while Windows rebuilds the device.
    pub fn set(&self, format: Option<&str>) -> Result<(), AudioError> {
        let known = format.map(|id| find(id).ok_or_else(unsupported)).transpose()?;
        let id = HSTRING::from(known.map_or(OFF, |known| known.id));
        let status = self.config.SetDefaultSpatialAudioFormatAsync(&id)?.join()?.Status()?;
        let app = known.map_or("Windows", |known| known.app);
        match status {
            Status::Succeeded => Ok(()),
            Status::LicenseExpired | Status::LicenseNotValidForAudioEndpoint => Err(AudioError::SpatialRefused(
                format!("This PC has no licence for that sound format on this device. Check the {app} app on the PC."),
            )),
            Status::NotSupportedOnAudioEndpoint => Err(unsupported()),
            _ => Err(AudioError::SpatialRefused("Windows did not allow changing the spatial sound.".into())),
        }
    }
}

impl Drop for SpatialWatch {
    fn drop(&mut self) {
        let _ = self.config.RemoveConfigurationChanged(self.token);
    }
}

fn unsupported() -> AudioError {
    AudioError::SpatialRefused("This device does not support that sound format.".into())
}

fn find(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.id.eq_ignore_ascii_case(id))
}

/// The active format in the spelling clients see, or `None` for off. A format
/// this program does not know keeps its own ID.
fn current(id: &str) -> Option<String> {
    match find(id) {
        Some(known) => Some(known.id.to_owned()),
        None if id.is_empty() || id == OFF => None,
        None => Some(id.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_and_unknown_formats_are_told_apart() {
        assert_eq!(current(OFF), None);
        assert_eq!(current(""), None);
        assert_eq!(current("{new}"), Some("{new}".into()));
        assert_eq!(current(&KNOWN[0].id.to_lowercase()), Some(KNOWN[0].id.into()));
    }
}
