//! What travels over the WebSocket, besides the changes in `model`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::media::{Action, Player};
use crate::model::{Command, Peaks, Snapshot};

pub const PROTOCOL: u64 = 1;

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ServerMessage<'a> {
    Snapshot {
        protocol: u64,
        server_id: &'a str,
        server_name: &'a str,
        /// Matches `origin.client` in changes this client caused.
        client_id: &'a str,
        /// This server knows `showApp`. Older ones leave this out.
        show_apps: bool,
        #[serde(flatten)]
        snapshot: &'a Snapshot,
    },
    Peaks {
        #[serde(flatten)]
        peaks: &'a Peaks,
    },
    /// Everything that can be played or paused. No `seq`: it is always whole.
    Media {
        players: &'a [Player],
    },
    Ack {
        req: u64,
    },
    Error {
        /// `None` when the message was too broken to tell.
        req: Option<u64>,
        code: &'a str,
        message: &'a str,
    },
}

#[derive(Debug, PartialEq)]
pub enum ClientMessage {
    Hello { protocol: u64, client_name: String },
    SetMeters { enabled: bool },
    Resync,
    Command { req: u64, command: Command },
    ShowApp { req: u64, id: String },
    Media { req: u64, player: String, action: Action },
}

#[derive(Debug, PartialEq)]
pub struct BadMessage {
    pub req: Option<u64>,
    pub reason: String,
}

impl ClientMessage {
    pub fn parse(text: &str) -> Result<Self, BadMessage> {
        let value: Value =
            serde_json::from_str(text).map_err(|error| BadMessage { req: None, reason: error.to_string() })?;
        let req = value["req"].as_u64();
        let bad = |reason: &str| BadMessage { req, reason: reason.to_owned() };
        match value["type"].as_str() {
            Some("hello") => Ok(Self::Hello {
                protocol: value["protocol"].as_u64().ok_or_else(|| bad("\"protocol\" must be a number"))?,
                client_name: value["clientName"].as_str().unwrap_or_default().to_owned(),
            }),
            Some("setMeters") => Ok(Self::SetMeters {
                enabled: value["enabled"].as_bool().ok_or_else(|| bad("\"enabled\" must be true or false"))?,
            }),
            Some("resync") => Ok(Self::Resync),
            Some(kind) => {
                let req = req.ok_or_else(|| bad("\"req\" must be a number"))?;
                let text = |key: &str| {
                    value[key].as_str().map(str::to_owned).ok_or_else(|| bad(&format!("\"{key}\" must be text")))
                };
                match kind {
                    "showApp" => return Ok(Self::ShowApp { req, id: text("id")? }),
                    "media" => {
                        let action = Action::deserialize(&value["action"]).map_err(|error| bad(&error.to_string()))?;
                        return Ok(Self::Media { req, player: text("player")?, action });
                    }
                    _ => {}
                }
                let command = serde_json::from_value(value).map_err(|error| bad(&error.to_string()))?;
                Ok(Self::Command { req, command })
            }
            None => Err(bad("\"type\" is missing")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_kind_of_message() {
        assert_eq!(
            ClientMessage::parse(r#"{"type":"hello","protocol":1,"clientName":"Tablet"}"#),
            Ok(ClientMessage::Hello { protocol: 1, client_name: "Tablet".into() })
        );
        assert_eq!(ClientMessage::parse(r#"{"type":"resync"}"#), Ok(ClientMessage::Resync));
        assert_eq!(
            ClientMessage::parse(r#"{"type":"setMeters","enabled":false}"#),
            Ok(ClientMessage::SetMeters { enabled: false })
        );
        assert_eq!(
            ClientMessage::parse(r#"{"type":"setMic","req":4,"muted":true}"#),
            Ok(ClientMessage::Command { req: 4, command: Command::SetMic { volume: None, muted: Some(true) } })
        );
        assert_eq!(
            ClientMessage::parse(r#"{"type":"showApp","req":5,"id":"a"}"#),
            Ok(ClientMessage::ShowApp { req: 5, id: "a".into() })
        );
        assert_eq!(
            ClientMessage::parse(r#"{"type":"media","req":6,"player":"p","action":"previous"}"#),
            Ok(ClientMessage::Media { req: 6, player: "p".into(), action: Action::Previous })
        );
    }

    #[test]
    fn a_bad_message_still_reports_its_request() {
        assert_eq!(ClientMessage::parse(r#"{"type":"nope","req":9}"#).unwrap_err().req, Some(9));
        assert_eq!(ClientMessage::parse(r#"{"type":"setApp","req":9}"#).unwrap_err().req, Some(9));
        assert_eq!(ClientMessage::parse(r#"{"type":"showApp","req":9}"#).unwrap_err().req, Some(9));
        let dance = r#"{"type":"media","req":9,"player":"p","action":"dance"}"#;
        assert_eq!(ClientMessage::parse(dance).unwrap_err().req, Some(9));
        assert_eq!(ClientMessage::parse("not json").unwrap_err().req, None);
        assert_eq!(ClientMessage::parse(r#"{"type":"setMic","muted":true}"#).unwrap_err().req, None);
        assert_eq!(ClientMessage::parse("[]").unwrap_err().req, None);
    }
}
