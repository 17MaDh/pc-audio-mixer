//! Types shared by the audio engine and its clients. No Windows types here.
//! The JSON shapes are specified in `docs/protocol.md`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Strip ID for Windows' own notification sounds, which belong to no program.
pub const SYSTEM_SOUNDS_ID: &str = "system-sounds";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Flow {
    Output,
    Input,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub flow: Flow,
    /// `None` for inputs, and for outputs without spatial sound.
    pub spatial: Option<Spatial>,
}

/// The spatial sound setting of an output device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Spatial {
    /// The ID of the chosen format. `None` is off.
    pub format: Option<String>,
    /// What the device can use. Some may still need a licence.
    pub formats: Vec<SpatialFormat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpatialFormat {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Defaults {
    pub output: Option<String>,
    pub input: Option<String>,
}

impl Defaults {
    pub fn get(&self, flow: Flow) -> Option<&str> {
        match flow {
            Flow::Output => self.output.as_deref(),
            Flow::Input => self.input.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Level {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub level: Level,
    /// At least one of the app's sessions is playing.
    pub active: bool,
    /// The device this app is pinned to. `None` follows the system default.
    pub route: Option<String>,
    /// Changes when the icon may have changed. `None` when there is no icon.
    pub icon_rev: Option<String>,
    #[serde(skip)]
    pub program: Option<Program>,
}

/// Why a request was not carried out: the `code` and `message` of a protocol
/// error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

/// Where an app comes from. Stays on the PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub path: String,
    /// Set for Store apps, whose icon lives in their package.
    pub store_id: Option<String>,
}

/// Everything a client needs to draw the mixer.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MixerState {
    /// `None` when there is no output device.
    pub master: Option<Level>,
    /// `None` when there is no input device.
    pub mic: Option<Level>,
    pub defaults: Defaults,
    pub devices: Vec<Device>,
    pub apps: Vec<App>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub seq: u64,
    #[serde(flatten)]
    pub state: MixerState,
}

/// A partial update: only the fields that changed are present.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LevelChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
}

impl LevelChange {
    fn between(old: Option<Level>, new: Level) -> Self {
        Self {
            volume: (old.map(|o| o.volume) != Some(new.volume)).then_some(new.volume),
            muted: (old.map(|o| o.muted) != Some(new.muted)).then_some(new.muted),
        }
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Change {
    MasterChanged {
        #[serde(flatten)]
        level: LevelChange,
    },
    MicChanged {
        #[serde(flatten)]
        level: LevelChange,
    },
    AppChanged {
        id: String,
        #[serde(flatten)]
        level: LevelChange,
        #[serde(skip_serializing_if = "Option::is_none")]
        active: Option<bool>,
        /// Outer `None`: unchanged. Inner `None`: now follows the default.
        #[serde(skip_serializing_if = "Option::is_none")]
        route: Option<Option<String>>,
    },
    AppAdded {
        app: App,
    },
    AppRemoved {
        id: String,
    },
    DevicesChanged {
        devices: Vec<Device>,
        defaults: Defaults,
    },
}

/// The client request that caused a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Origin {
    pub client: String,
    pub req: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    #[serde(flatten)]
    pub change: Change,
    pub seq: u64,
    /// `None` when the change was made on the PC.
    pub origin: Option<Origin>,
}

/// One meter frame. Silent apps are left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Peaks {
    pub master: f32,
    pub mic: f32,
    pub apps: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Command {
    SetMaster {
        volume: Option<f32>,
        muted: Option<bool>,
    },
    SetMic {
        volume: Option<f32>,
        muted: Option<bool>,
    },
    SetApp {
        id: String,
        volume: Option<f32>,
        muted: Option<bool>,
    },
    RouteApp {
        id: String,
        device_id: Option<String>,
    },
    SetDefaultDevice {
        flow: Flow,
        device_id: String,
        #[serde(default)]
        communications: bool,
    },
    SetSpatialSound {
        device_id: String,
        /// `None` turns spatial sound off.
        format: Option<String>,
    },
}

impl Command {
    /// True when `later` makes this command pointless: both only move the same
    /// fader. Lets a fast drag skip straight to the newest position.
    pub fn superseded_by(&self, later: &Command) -> bool {
        use Command::*;
        match (self, later) {
            (SetMaster { muted: None, .. }, SetMaster { volume: Some(_), .. })
            | (SetMic { muted: None, .. }, SetMic { volume: Some(_), .. }) => true,
            (SetApp { id: a, muted: None, .. }, SetApp { id: b, volume: Some(_), .. }) => a == b,
            _ => false,
        }
    }
}

/// The changes that turn `old` into `new`.
pub fn diff(old: &MixerState, new: &MixerState) -> Vec<Change> {
    let mut changes = Vec::new();

    if old.devices != new.devices || old.defaults != new.defaults {
        changes.push(Change::DevicesChanged { devices: new.devices.clone(), defaults: new.defaults.clone() });
    }

    // A device that vanished is covered by `defaults` turning null above.
    if let Some(master) = new.master {
        let level = LevelChange::between(old.master, master);
        if !level.is_empty() {
            changes.push(Change::MasterChanged { level });
        }
    }
    if let Some(mic) = new.mic {
        let level = LevelChange::between(old.mic, mic);
        if !level.is_empty() {
            changes.push(Change::MicChanged { level });
        }
    }

    for app in &old.apps {
        if !new.apps.iter().any(|a| a.id == app.id) {
            changes.push(Change::AppRemoved { id: app.id.clone() });
        }
    }
    for app in &new.apps {
        let Some(before) = old.apps.iter().find(|a| a.id == app.id) else {
            changes.push(Change::AppAdded { app: app.clone() });
            continue;
        };
        let level = LevelChange::between(Some(before.level), app.level);
        let active = (before.active != app.active).then_some(app.active);
        let route = (before.route != app.route).then(|| app.route.clone());
        if !level.is_empty() || active.is_some() || route.is_some() {
            changes.push(Change::AppChanged { id: app.id.clone(), level, active, route });
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(id: &str) -> App {
        App {
            id: id.into(),
            name: id.to_uppercase(),
            level: Level { volume: 0.5, muted: false },
            active: true,
            route: None,
            icon_rev: None,
            program: None,
        }
    }

    fn state(apps: Vec<App>) -> MixerState {
        MixerState { master: Some(Level { volume: 0.5, muted: false }), apps, ..Default::default() }
    }

    #[test]
    fn identical_states_produce_no_changes() {
        assert_eq!(diff(&state(vec![app("a")]), &state(vec![app("a")])), vec![]);
    }

    #[test]
    fn diff_reports_only_what_changed() {
        let mut louder = app("a");
        louder.level.volume = 0.75;
        assert_eq!(
            diff(&state(vec![app("a"), app("b")]), &state(vec![louder, app("c")])),
            vec![
                Change::AppRemoved { id: "b".into() },
                Change::AppChanged {
                    id: "a".into(),
                    level: LevelChange { volume: Some(0.75), muted: None },
                    active: None,
                    route: None,
                },
                Change::AppAdded { app: app("c") },
            ]
        );
    }

    #[test]
    fn master_reappearing_sends_the_whole_level() {
        let gone = MixerState::default();
        assert_eq!(
            diff(&gone, &state(vec![])),
            vec![Change::MasterChanged { level: LevelChange { volume: Some(0.5), muted: Some(false) } }]
        );
    }

    #[test]
    fn event_json_omits_unchanged_fields() {
        let event = Event {
            change: Change::MasterChanged { level: LevelChange { volume: Some(0.5), muted: None } },
            seq: 121,
            origin: Some(Origin { client: "c7".into(), req: 41 }),
        };
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            json!({"type":"masterChanged","volume":0.5,"seq":121,"origin":{"client":"c7","req":41}})
        );
    }

    #[test]
    fn event_json_tells_route_cleared_from_route_unchanged() {
        let changed = |route| {
            serde_json::to_value(Change::AppChanged {
                id: "a".into(),
                level: LevelChange::default(),
                active: None,
                route,
            })
            .unwrap()
        };
        assert_eq!(changed(Some(None)), json!({"type":"appChanged","id":"a","route":null}));
        assert_eq!(changed(None), json!({"type":"appChanged","id":"a"}));
    }

    #[test]
    fn snapshot_json_is_flat() {
        let snapshot = Snapshot { seq: 7, state: state(vec![app("a")]) };
        assert_eq!(
            serde_json::to_value(snapshot).unwrap(),
            json!({
                "seq": 7,
                "master": {"volume":0.5,"muted":false},
                "mic": null,
                "defaults": {"output":null,"input":null},
                "devices": [],
                "apps": [{"id":"a","name":"A","volume":0.5,"muted":false,"active":true,"route":null,"iconRev":null}]
            })
        );
    }

    #[test]
    fn a_new_spatial_format_is_a_device_change() {
        let speakers = |format: Option<&str>| {
            let formats = vec![SpatialFormat { id: "{a}".into(), name: "Sonic".into() }];
            let spatial = Some(Spatial { format: format.map(str::to_owned), formats });
            let device = Device { id: "d".into(), name: "Speakers".into(), flow: Flow::Output, spatial };
            MixerState { devices: vec![device], ..Default::default() }
        };
        let changes = diff(&speakers(None), &speakers(Some("{a}")));
        assert_eq!(
            serde_json::to_value(changes).unwrap(),
            json!([{
                "type": "devicesChanged",
                "devices": [{
                    "id": "d", "name": "Speakers", "flow": "output",
                    "spatial": {"format": "{a}", "formats": [{"id": "{a}", "name": "Sonic"}]}
                }],
                "defaults": {"output": null, "input": null}
            }])
        );
    }

    #[test]
    fn commands_parse_from_protocol_json() {
        let parse = |v| serde_json::from_value::<Command>(v).unwrap();
        assert_eq!(
            parse(json!({"type":"setApp","req":43,"id":"a","volume":0.4})),
            Command::SetApp { id: "a".into(), volume: Some(0.4), muted: None }
        );
        assert_eq!(
            parse(json!({"type":"routeApp","req":44,"id":"a","deviceId":null})),
            Command::RouteApp { id: "a".into(), device_id: None }
        );
        assert_eq!(
            parse(json!({"type":"setDefaultDevice","flow":"output","deviceId":"d"})),
            Command::SetDefaultDevice { flow: Flow::Output, device_id: "d".into(), communications: false }
        );
        assert_eq!(
            parse(json!({"type":"setSpatialSound","req":45,"deviceId":"d","format":"{a}"})),
            Command::SetSpatialSound { device_id: "d".into(), format: Some("{a}".into()) }
        );
    }

    #[test]
    fn only_moves_of_the_same_fader_are_superseded() {
        let app = |id: &str, volume, muted| Command::SetApp { id: id.into(), volume, muted };
        let old = app("a", Some(0.1), None);
        assert!(old.superseded_by(&app("a", Some(0.2), None)));
        assert!(!old.superseded_by(&app("b", Some(0.2), None)));
        assert!(!old.superseded_by(&app("a", None, Some(true))));
        // A mute must never be lost.
        assert!(!app("a", Some(0.1), Some(true)).superseded_by(&app("a", Some(0.2), None)));
    }
}
