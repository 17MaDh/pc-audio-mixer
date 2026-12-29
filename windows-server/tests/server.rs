//! Drives a real server over real connections, the way a tablet would.
//!
//! The ignored tests need a working output device. They change the volume and
//! route of the bundled `test_tone` program, and for a moment the spatial
//! sound of an output that is not the default and has it off. Run them with
//! `cargo test --test server -- --include-ignored`. Two of them also bring the
//! window of the bundled `test_player` to the front for a moment.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use pc_audio_mixer::audio::AudioHandle;
use pc_audio_mixer::audio::process::Process;
use pc_audio_mixer::config::ConfigStore;
use pc_audio_mixer::media::MediaHandle;
use pc_audio_mixer::model::Program;
use pc_audio_mixer::server::Server;
use pc_audio_mixer::show;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsIconic, SetForegroundWindow,
};

struct TestServer {
    server: Arc<Server>,
    address: String,
    dir: PathBuf,
}

impl TestServer {
    async fn start() -> Self {
        let dir = std::env::temp_dir().join(format!("pc-audio-mixer-server-test-{:016x}", rand::random::<u64>()));
        let config = ConfigStore::load(&dir).unwrap();
        let server = Server::new(AudioHandle::start().unwrap(), MediaHandle::start(), config, "TEST-PC".into());
        // Loopback only: no firewall prompt, and nobody else can connect.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(server.clone().run(listener));
        Self { server, address, dir }
    }

    fn token(&self) -> String {
        self.server.config.add_client("Test").unwrap()
    }

    async fn http(&self, request: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        let mut stream = TcpStream::connect(&self.address).await.unwrap();
        let mut text = format!("{request} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n");
        for (name, value) in headers {
            text += &format!("{name}: {value}\r\n");
        }
        text += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        stream.write_all(text.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        Reply { status, head, body: raw[split + 4..].to_vec() }
    }

    async fn pair(&self, code: &str) -> Reply {
        self.http("POST /pair", &[], &json!({"code": code, "clientName": "Tablet"}).to_string()).await
    }

    /// The HTTP status if the server refuses the connection.
    async fn open(&self, headers: &[(&'static str, &str)]) -> Result<Client, u16> {
        let mut request = format!("ws://{}/ws", self.address).into_client_request().unwrap();
        for (name, value) in headers {
            request.headers_mut().insert(*name, value.parse().unwrap());
        }
        match connect_async(request).await {
            Ok((socket, _)) => Ok(Client { socket, id: String::new() }),
            Err(WsError::Http(response)) => Err(response.status().as_u16()),
            Err(error) => panic!("{error}"),
        }
    }

    /// Connects, says hello, and returns the snapshot.
    async fn join(&self, token: &str) -> (Client, Value) {
        let mut client = self.open(&[("authorization", &format!("Bearer {token}"))]).await.unwrap();
        client.send(json!({"type":"hello","protocol":1,"clientName":"Tablet"})).await;
        let snapshot = client.next_of("snapshot").await;
        client.id = snapshot["clientId"].as_str().unwrap().to_owned();
        (client, snapshot)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

struct Client {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    id: String,
}

impl Client {
    async fn send(&mut self, message: Value) {
        self.socket.send(Message::text(message.to_string())).await.unwrap();
    }

    /// `None` once the server has hung up.
    async fn next(&mut self) -> Option<Value> {
        loop {
            match timeout(Duration::from_secs(8), self.socket.next()).await.expect("the server went quiet") {
                Some(Ok(Message::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                Some(Ok(_)) => {}
            }
        }
    }

    async fn next_of(&mut self, kind: &str) -> Value {
        self.next_where(|message| message["type"] == kind).await
    }

    async fn next_where(&mut self, mut wanted: impl FnMut(&Value) -> bool) -> Value {
        let give_up = Instant::now() + Duration::from_secs(10);
        loop {
            let message = self.next().await.expect("the server hung up");
            if wanted(&message) {
                return message;
            }
            assert!(Instant::now() < give_up, "the expected message never came");
        }
    }
}

#[tokio::test]
async fn strangers_are_refused() {
    let test = TestServer::start().await;
    assert_eq!(test.open(&[]).await.err(), Some(401));
    assert_eq!(test.open(&[("authorization", "Bearer nope")]).await.err(), Some(401));
    assert_eq!(test.http("GET /icons/abc.png", &[], "").await.status, 401);
    assert_eq!(test.http("GET /art/abc", &[], "").await.status, 401);
    assert_eq!(test.pair("123456").await.json()["code"], "PAIRING_CLOSED");
}

#[tokio::test]
async fn websites_are_refused_even_with_a_token() {
    let test = TestServer::start().await;
    let bearer = format!("Bearer {}", test.token());
    let origin = ("origin", "https://example.com");
    assert_eq!(test.open(&[("authorization", &bearer), origin]).await.err(), Some(403));
    let code = test.server.pairing.open();
    let body = json!({"code": code}).to_string();
    assert_eq!(test.http("POST /pair", &[origin], &body).await.status, 403);
}

#[tokio::test]
async fn pairing_gives_a_token_that_works() {
    let test = TestServer::start().await;
    let code = test.server.pairing.open();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    let refused = test.pair(wrong).await;
    assert_eq!((refused.status, &refused.json()["code"]), (403, &json!("WRONG_CODE")));

    let reply = test.pair(&code).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["serverName"], "TEST-PC");
    assert_eq!(test.pair(&code).await.json()["code"], "PAIRING_CLOSED");

    let (_, snapshot) = test.join(reply.json()["token"].as_str().unwrap()).await;
    assert_eq!(snapshot["protocol"], 1);
    assert_eq!(snapshot["serverId"], reply.json()["serverId"]);
    assert!(snapshot["seq"].is_u64() && snapshot["apps"].is_array() && snapshot["devices"].is_array());
}

#[tokio::test]
async fn the_first_message_must_be_a_matching_hello() {
    let test = TestServer::start().await;
    let bearer = format!("Bearer {}", test.token());
    for (message, code) in
        [(json!({"type":"hello","protocol":99}), "UNSUPPORTED_PROTOCOL"), (json!({"type":"resync"}), "BAD_REQUEST")]
    {
        let mut client = test.open(&[("authorization", &bearer)]).await.unwrap();
        client.send(message).await;
        assert_eq!(client.next().await.unwrap()["code"], code);
        assert_eq!(client.next().await, None);
    }
}

#[tokio::test]
async fn bad_requests_get_an_answer_and_keep_the_connection() {
    let test = TestServer::start().await;
    let (mut client, snapshot) = test.join(&test.token()).await;
    // They are listed only once Windows has played one.
    let listed = snapshot["apps"].as_array().unwrap().iter().any(|app| app["id"] == "system-sounds");
    let system_sounds = if listed { "SHOW_FAILED" } else { "APP_NOT_FOUND" };
    for (message, req, code) in [
        (json!({"type":"setApp","req":1,"id":"nope","volume":0.5}), json!(1), "APP_NOT_FOUND"),
        (json!({"type":"routeApp","req":2,"id":"nope","deviceId":"nope"}), json!(2), "DEVICE_NOT_FOUND"),
        (json!({"type":"setDefaultDevice","req":3,"flow":"output","deviceId":"x"}), json!(3), "DEVICE_NOT_FOUND"),
        (json!({"type":"setSpatialSound","req":5,"deviceId":"x","format":null}), json!(5), "DEVICE_NOT_FOUND"),
        (json!({"type":"dance","req":4}), json!(4), "BAD_REQUEST"),
        (json!({"type":"showApp","req":6,"id":"nope"}), json!(6), "APP_NOT_FOUND"),
        (json!({"type":"showApp","req":7,"id":"system-sounds"}), json!(7), system_sounds),
        (json!({"type":"media","req":8,"player":"nope","action":"next"}), json!(8), "PLAYER_NOT_FOUND"),
        (json!({"type":"setMic","muted":true}), Value::Null, "BAD_REQUEST"),
    ] {
        client.send(message).await;
        let error = client.next_of("error").await;
        assert_eq!((&error["req"], &error["code"]), (&req, &json!(code)));
    }
    client.send(json!({"type":"resync"})).await;
    client.next_of("snapshot").await;
}

#[tokio::test]
async fn forgetting_devices_disconnects_them() {
    let test = TestServer::start().await;
    let token = test.token();
    let (mut client, _) = test.join(&token).await;
    test.server.config.forget_clients().unwrap();
    while client.next().await.is_some() {}
    assert_eq!(test.open(&[("authorization", &format!("Bearer {token}"))]).await.err(), Some(401));
}

#[tokio::test]
#[ignore = "takes 20 seconds"]
async fn a_client_that_vanishes_is_dropped() {
    let test = TestServer::start().await;
    let (mut client, _) = test.join(&test.token()).await;
    client.send(json!({"type":"setMeters","enabled":false})).await;
    // Not reading means not answering pings, like a tablet out of range.
    sleep(Duration::from_secs(21)).await;
    let closed = timeout(Duration::from_secs(1), async { while client.next().await.is_some() {} }).await;
    assert!(closed.is_ok(), "still connected");
}

/// Held by tests that use the tone player, which is one app however many run.
static TONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn example(program: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    // Cargo versions differ in how deep they put test programs.
    let found = exe.ancestors().map(|dir| dir.join("examples").join(program)).find(|path| path.exists());
    found.expect("run `cargo build --examples` first")
}

/// One of the bundled players, stopped when the test ends.
struct Tone(Child);

impl Tone {
    fn play() -> Self {
        Self::run("test_tone.exe", &["0.01", "60"])
    }

    fn run(program: &str, args: &[&str]) -> Self {
        Self(Command::new(example(program)).args(args).spawn().unwrap())
    }
}

impl Drop for Tone {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

const SONIC: &str = "{B53D940C-B846-4831-9F76-D102B9B725A0}";

/// Windows cuts off every session on a device that changes format. The apps
/// must stay on the mixer, and still answer.
#[tokio::test]
#[ignore = "needs a second output device with spatial sound off"]
async fn apps_survive_a_change_of_spatial_sound() {
    let _turn = TONE.lock().await;
    let test = TestServer::start().await;
    let (mut client, snapshot) = test.join(&test.token()).await;
    let device = snapshot["devices"].as_array().unwrap().iter().find(|d| {
        let formats = d["spatial"]["formats"].as_array();
        d["id"] != snapshot["defaults"]["output"]
            && d["spatial"]["format"].is_null()
            && formats.is_some_and(|formats| formats.iter().any(|f| f["id"] == SONIC))
    });
    let device = &device.expect("no second output with spatial sound off")["id"];
    let _tone = Tone::play();
    let added = client.next_where(|m| m["type"] == "appAdded" && m["app"]["name"] == "test_tone").await;
    let id = added["app"]["id"].as_str().unwrap().to_owned();
    client.send(json!({"type":"routeApp","req":1,"id":id,"deviceId":device})).await;
    client.next_where(|m| m["type"] == "ack").await;
    sleep(Duration::from_secs(1)).await;

    // Off again before any check, so a failure leaves nothing changed.
    let mut seen = Vec::new();
    for (req, format) in [(2, json!(SONIC)), (3, Value::Null)] {
        client.send(json!({"type":"setSpatialSound","req":req,"deviceId":device,"format":format})).await;
        loop {
            let message = client.next().await.unwrap();
            let done = message["req"] == req;
            seen.push(message);
            if done {
                break;
            }
        }
        sleep(Duration::from_secs(1)).await;
    }
    client.send(json!({"type":"setApp","req":4,"id":id,"volume":0.5})).await;
    client
        .next_where(|m| {
            seen.push(m.clone());
            m["req"] == 4
        })
        .await;
    client.send(json!({"type":"setApp","req":5,"id":id,"volume":1.0})).await;
    client.next_where(|m| m["req"] == 5).await;
    // Windows remembers the route, even for the next run.
    client.send(json!({"type":"routeApp","req":6,"id":id,"deviceId":null})).await;
    client.next_where(|m| m["req"] == 6).await;

    let formats = seen.iter().filter(|m| m["type"] == "devicesChanged").map(|m| {
        let devices = m["devices"].as_array().unwrap();
        devices.iter().find(|d| d["id"] == *device).unwrap()["spatial"]["format"].clone()
    });
    assert_eq!(formats.collect::<Vec<_>>(), [json!(SONIC), Value::Null]);
    assert!(!seen.iter().any(|m| m["type"] == "appRemoved" && m["id"] == id.as_str()), "the app was lost");
    assert!(seen.iter().any(|m| m["type"] == "appChanged" && m["volume"] == 0.5), "the app no longer answers");
    assert!(!seen.iter().any(|m| m["type"] == "error"), "{seen:?}");
}

#[tokio::test]
#[ignore = "needs an output device"]
async fn two_clients_control_a_playing_app_together() {
    let _turn = TONE.lock().await;
    let test = TestServer::start().await;
    let token = test.token();
    let (mut one, _) = test.join(&token).await;
    let tone = Tone::play();
    let added = one.next_where(|m| m["type"] == "appAdded" && m["app"]["name"] == "test_tone").await;
    let id = added["app"]["id"].as_str().unwrap().to_owned();
    let (mut two, snapshot) = test.join(&token).await;
    assert_ne!(one.id, two.id);
    let app = snapshot["apps"].as_array().unwrap().iter().find(|a| a["id"] == id.as_str()).unwrap();
    assert_eq!(app["route"], Value::Null, "the tone must start on the default device");

    // Meters move for both.
    for client in [&mut one, &mut two] {
        client.next_where(|m| m["type"] == "peaks" && m["apps"][&id].as_f64() > Some(0.001)).await;
    }

    // Both see a change, both can tell who made it, and it comes before the ack.
    one.send(json!({"type":"setApp","req":10,"id":id,"volume":0.25})).await;
    let mut seen = Vec::new();
    loop {
        let message = one.next_where(|m| m["type"] == "appChanged" || m["type"] == "ack").await;
        let done = message["type"] == "ack";
        seen.push(message);
        if done {
            break;
        }
    }
    let origin = json!({"client": one.id, "req": 10});
    assert!(seen.iter().any(|m| m["volume"] == 0.25 && m["origin"] == origin), "{seen:?}");
    let change = two.next_where(|m| m["volume"] == 0.25).await;
    assert_eq!(change["origin"], origin);

    // Route to another output and back.
    let current = snapshot["defaults"]["output"].as_str().unwrap();
    let devices = snapshot["devices"].as_array().unwrap();
    let other = devices.iter().find(|d| d["flow"] == "output" && d["id"] != current);
    if let Some(other) = other {
        two.send(json!({"type":"routeApp","req":11,"id":id,"deviceId":other["id"]})).await;
        one.next_where(|m| m["route"] == other["id"]).await;
        two.next_where(|m| m["type"] == "ack" && m["req"] == 11).await;
        two.send(json!({"type":"routeApp","req":12,"id":id,"deviceId":null})).await;
        two.next_where(|m| m["type"] == "ack" && m["req"] == 12).await;
    }

    // The icon is a PNG, and is not sent twice.
    let bearer = format!("Bearer {token}");
    let path = format!("GET /icons/{id}.png");
    let icon = test.http(&path, &[("Authorization", &bearer)], "").await;
    assert_eq!(icon.status, 200);
    assert!(icon.body.starts_with(b"\x89PNG"));
    let etag = icon.head.lines().find_map(|l| l.strip_prefix("etag: ")).unwrap();
    let again = test.http(&path, &[("Authorization", &bearer), ("If-None-Match", etag)], "").await;
    assert_eq!((again.status, again.body.len()), (304, 0));

    // Put the volume back. Then the app quits, and a client that rejoins agrees.
    one.send(json!({"type":"setApp","req":13,"id":id,"volume":1.0})).await;
    one.next_where(|m| m["type"] == "ack" && m["req"] == 13).await;
    drop(tone);
    one.next_where(|m| m["type"] == "appRemoved" && m["id"] == id.as_str()).await;
    drop(one);
    let (_, snapshot) = test.join(&token).await;
    assert!(!snapshot["apps"].as_array().unwrap().iter().any(|a| a["id"] == id.as_str()));
}

fn front_window() -> (u32, HWND) {
    let mut pid = 0;
    // SAFETY: only reads.
    unsafe {
        let window = GetForegroundWindow();
        GetWindowThreadProcessId(window, Some(&mut pid));
        (pid, window)
    }
}

/// The player's window opens for a moment, then the one before it returns.
#[tokio::test]
#[ignore = "needs an output device and an unlocked screen"]
async fn a_player_is_controlled_and_its_window_shown() {
    let test = TestServer::start().await;
    let token = test.token();
    let (mut client, snapshot) = test.join(&token).await;
    assert_eq!(snapshot["showApps"], true);
    let player = Tone::run("test_player.exe", &["40"]);

    fn ours(message: &Value) -> Option<Value> {
        message["players"].as_array()?.iter().find(|p| p["artist"] == "Nobody").cloned()
    }
    let playing = |title: &'static str, playing: bool| {
        move |m: &Value| ours(m).is_some_and(|p| p["title"] == title && p["playing"] == playing && p["art"].is_string())
    };
    let first = ours(&client.next_where(playing("First track", true)).await).unwrap();
    assert_eq!((&first["canPlayPause"], &first["canNext"]), (&json!(true), &json!(true)));

    let id = &first["id"];
    for (req, action, title, state) in [
        (1, "pause", "First track", false),
        (2, "play", "First track", true),
        (3, "next", "Second track", true),
        (4, "previous", "First track", true),
    ] {
        client.send(json!({"type":"media","req":req,"player":id,"action":action})).await;
        // The answer and the change come in either order.
        let wanted = playing(title, state);
        let (mut answered, mut changed) = (false, false);
        while !(answered && changed) {
            let message = client.next_where(|m| m["type"] != "peaks").await;
            assert_ne!(message["type"], "error", "{action}: {message}");
            answered |= message["type"] == "ack";
            changed |= wanted(&message);
        }
    }

    let bearer = format!("Bearer {token}");
    let path = format!("GET /art/{}", first["art"].as_str().unwrap());
    let art = test.http(&path, &[("Authorization", &bearer)], "").await;
    assert_eq!(art.status, 200);
    assert!(art.body.starts_with(b"\x89PNG"), "{}", art.head);

    client.send(json!({"type":"resync"})).await;
    let apps = client.next_of("snapshot").await["apps"].clone();
    let app = apps.as_array().unwrap().iter().find(|a| a["name"] == "test_player").expect("not on the mixer").clone();
    let (_, before) = front_window();
    client.send(json!({"type":"showApp","req":9,"id":app["id"]})).await;
    let answer = client.next_where(|m| m["req"] == 9).await;
    sleep(Duration::from_millis(500)).await;
    let (pid, window) = front_window();
    // SAFETY: only reads, then gives the screen back.
    let minimized = unsafe { IsIconic(window) }.as_bool();
    let _ = unsafe { SetForegroundWindow(before) };
    assert_eq!(answer["type"], "ack", "{answer}");
    assert_eq!((pid, minimized), (player.0.id(), false));

    drop(player);
    client.next_where(|m| m["type"] == "media" && ours(m).is_none()).await;
}

/// Programs that hide in the system tray have no window until opened again.
#[test]
#[ignore = "needs an unlocked screen"]
fn a_program_without_a_window_is_opened() {
    let path = example("test_player.exe").display().to_string();
    let (_, before) = front_window();
    show::show(&Program { path: path.clone(), store_id: None }).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    // Its window starts minimized, so asking again shows it.
    show::show(&Program { path: path.clone(), store_id: None }).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let (pid, _) = front_window();
    // SAFETY: gives the screen back.
    let _ = unsafe { SetForegroundWindow(before) };
    let shown = Process::open(pid).unwrap().path().unwrap();
    // Only the player: a failed test must not close the user's own program.
    if shown.eq_ignore_ascii_case(&path) {
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output();
    }
    assert!(shown.eq_ignore_ascii_case(&path), "{shown}");
}
