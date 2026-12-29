//! One connected tablet.

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use serde::Serialize;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{broadcast, watch};
use tokio::time::{Instant, interval, timeout};

use super::Server;
use super::messages::{BadMessage, ClientMessage, PROTOCOL, ServerMessage};
use crate::audio::Meters;
use crate::media::Playing;
use crate::model::{Event, Failure, Origin};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const PING_PERIOD: Duration = Duration::from_secs(5);
/// A tablet that left the network does not say goodbye.
const SILENCE_LIMIT: Duration = Duration::from_secs(15);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// The connection is over. There is nobody left to report an error to.
struct Gone;

type Outcome<T = ()> = Result<T, Gone>;

pub async fn run(
    server: Arc<Server>,
    socket: WebSocket,
    client_id: String,
    token_hash: String,
    revocations: watch::Receiver<u64>,
) {
    let mut session = Session { server, socket, client_id, last_seq: 0 };
    let Ok(name) = session.greet().await else { return };
    tracing::info!(client = session.client_id, name, "connected");
    let _ = session.serve(&token_hash, revocations).await;
    tracing::info!(client = session.client_id, name, "disconnected");
}

struct Session {
    server: Arc<Server>,
    socket: WebSocket,
    client_id: String,
    /// The newest change this client knows about.
    last_seq: u64,
}

impl Session {
    /// Waits for `hello` and returns the client's name.
    async fn greet(&mut self) -> Outcome<String> {
        let first = timeout(HELLO_TIMEOUT, self.receive()).await.map_err(|_| Gone)??;
        match first.as_deref().map(ClientMessage::parse) {
            Some(Ok(ClientMessage::Hello { protocol: PROTOCOL, client_name })) => Ok(super::clean_name(&client_name)),
            Some(Ok(ClientMessage::Hello { protocol, .. })) => {
                let message = format!("This PC speaks protocol {PROTOCOL}, not {protocol}. Update both sides.");
                self.send_error(None, "UNSUPPORTED_PROTOCOL", &message).await?;
                Err(Gone)
            }
            _ => {
                self.send_error(None, "BAD_REQUEST", "The first message must be \"hello\".").await?;
                Err(Gone)
            }
        }
    }

    async fn serve(&mut self, token_hash: &str, mut revocations: watch::Receiver<u64>) -> Outcome {
        let audio = self.server.audio.clone();
        // Subscribe before the snapshot, or a change could fall in between.
        let mut events = audio.events().map_err(|_| Gone)?;
        self.send_snapshot().await?;
        let mut media = self.server.media.watch();
        media.mark_changed();
        let mut meters = Some(audio.meters());
        let mut pings = interval(PING_PERIOD);
        let mut last_heard = Instant::now();

        loop {
            tokio::select! {
                text = self.receive() => {
                    let text = text?;
                    last_heard = Instant::now();
                    if let Some(text) = text {
                        self.handle(&text, &mut events, &mut meters).await?;
                    }
                }
                event = events.recv() => match event {
                    Ok(event) => self.forward(&event).await?,
                    Err(RecvError::Lagged(_)) => self.send_snapshot().await?,
                    Err(RecvError::Closed) => return Err(Gone),
                },
                peaks = next_frame(&mut meters) => self.send(&ServerMessage::Peaks { peaks: &peaks? }).await?,
                playing = next_playing(&mut media) => {
                    self.send(&ServerMessage::Media { players: &playing.players }).await?;
                }
                _ = pings.tick() => {
                    if last_heard.elapsed() > SILENCE_LIMIT {
                        return Err(Gone);
                    }
                    self.send_raw(Message::Ping(Bytes::new())).await?;
                }
                _ = revocations.changed() => {
                    if !self.server.config.is_paired(token_hash) {
                        return Err(Gone);
                    }
                }
            }
        }
    }

    async fn handle(
        &mut self,
        text: &str,
        events: &mut broadcast::Receiver<Arc<Event>>,
        meters: &mut Option<Meters>,
    ) -> Outcome {
        match ClientMessage::parse(text) {
            Ok(ClientMessage::Command { req, command }) => {
                let origin = Origin { client: self.client_id.clone(), req };
                let result = self.server.audio.send(command, Some(origin)).await;
                // The client must see the change before it hears "done".
                self.catch_up(events).await?;
                self.answer(req, result.map_err(Failure::from)).await
            }
            Ok(ClientMessage::ShowApp { req, id }) => {
                let result = self.server.show_app(&id).await;
                self.answer(req, result).await
            }
            Ok(ClientMessage::Media { req, player, action }) => {
                let result = self.server.media.send(player, action).await;
                self.answer(req, result).await
            }
            Ok(ClientMessage::SetMeters { enabled }) => {
                if enabled != meters.is_some() {
                    *meters = enabled.then(|| self.server.audio.meters());
                }
                Ok(())
            }
            Ok(ClientMessage::Resync) => self.send_snapshot().await,
            Ok(ClientMessage::Hello { .. }) => self.send_error(None, "BAD_REQUEST", "Already connected.").await,
            Err(BadMessage { req, reason }) => self.send_error(req, "BAD_REQUEST", &reason).await,
        }
    }

    async fn answer(&mut self, req: u64, result: Result<(), Failure>) -> Outcome {
        match result {
            Ok(()) => self.send(&ServerMessage::Ack { req }).await,
            Err(failure) => self.send_error(Some(req), failure.code, &failure.message).await,
        }
    }

    async fn catch_up(&mut self, events: &mut broadcast::Receiver<Arc<Event>>) -> Outcome {
        loop {
            match events.try_recv() {
                Ok(event) => self.forward(&event).await?,
                Err(TryRecvError::Lagged(_)) => self.send_snapshot().await?,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Closed) => return Err(Gone),
            }
        }
    }

    async fn forward(&mut self, event: &Event) -> Outcome {
        // Older changes are already part of the last snapshot.
        if event.seq > self.last_seq {
            self.last_seq = event.seq;
            self.send(event).await?;
        }
        Ok(())
    }

    async fn send_snapshot(&mut self) -> Outcome {
        let server = self.server.clone();
        let client_id = self.client_id.clone();
        let snapshot = server.audio.snapshot().await.map_err(|_| Gone)?;
        self.last_seq = snapshot.seq;
        self.send(&ServerMessage::Snapshot {
            protocol: PROTOCOL,
            server_id: &server.config.server_id(),
            server_name: &server.name,
            client_id: &client_id,
            show_apps: true,
            snapshot: &snapshot,
        })
        .await
    }

    async fn send_error(&mut self, req: Option<u64>, code: &str, message: &str) -> Outcome {
        self.send(&ServerMessage::Error { req, code, message }).await
    }

    async fn send(&mut self, message: &impl Serialize) -> Outcome {
        let text = serde_json::to_string(message).map_err(|_| Gone)?;
        self.send_raw(Message::Text(text.into())).await
    }

    async fn send_raw(&mut self, message: Message) -> Outcome {
        // A client that stops reading would otherwise block this task forever.
        match timeout(SEND_TIMEOUT, self.socket.send(message)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(Gone),
        }
    }

    /// The next text message. `None` for a pong or other sign of life.
    async fn receive(&mut self) -> Outcome<Option<String>> {
        match self.socket.recv().await {
            Some(Ok(Message::Text(text))) => Ok(Some(text.as_str().to_owned())),
            Some(Ok(Message::Close(_)) | Err(_)) | None => Err(Gone),
            Some(Ok(_)) => Ok(None),
        }
    }
}

/// Never finishes once media control has stopped for good.
async fn next_playing(media: &mut watch::Receiver<Arc<Playing>>) -> Arc<Playing> {
    match media.changed().await {
        Ok(()) => media.borrow_and_update().clone(),
        Err(_) => pending().await,
    }
}

/// Never finishes while meters are off.
async fn next_frame(meters: &mut Option<Meters>) -> Outcome<crate::model::Peaks> {
    match meters {
        Some(meters) => {
            meters.frames.changed().await.map_err(|_| Gone)?;
            Ok(meters.frames.borrow_and_update().clone())
        }
        None => pending().await,
    }
}
