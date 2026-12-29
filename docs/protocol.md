# Mixer protocol, version 1

JSON text frames over a WebSocket at `/ws`. Every message has a `type`. Fields are camelCase. Volumes and peaks run from `0.0` to `1.0`.

Implemented in `windows-server/src/model.rs` (state, changes, commands) and `windows-server/src/server/` (everything else).

## Connecting

| Endpoint | Purpose |
|---|---|
| `POST /pair` `{code, clientName}` → `{token, serverId, serverName}` | Swaps the 6-digit code for a long-lived token |
| `GET /ws` | Needs `Authorization: Bearer <token>` |
| `GET /icons/{appId}.png` | Same header. Sends an ETag |
| `GET /art/{artId}` | Same header. A cover picture |

- A code exists only while the pairing window is open. It lasts 2 minutes, works once, and is void after 5 wrong tries.
- The QR code holds `pcmixer://pair?v=1&host=…&port=…&code=…`. It never holds the token.
- The server stores only hashes of tokens.
- A refused pairing is a 403 with `{code, message}`. `code` is `PAIRING_CLOSED` or `WRONG_CODE`.
- A missing or unknown token is a 401. An icon that does not exist is a 404.
- Requests with an `Origin` header get a 403, so websites cannot reach the mixer.
- Traffic is not encrypted. Someone able to capture traffic on the network could read a token.

## Server to client

```jsonc
// First message, and again whenever a client falls behind
{"type":"snapshot","protocol":1,"seq":120,"serverId":"…","serverName":"DESK-PC",
 "clientId":"c7",                          // this connection, as seen in origin.client
 "showApps":true,                          // knows showApp. Missing on older servers
 "master":{"volume":0.62,"muted":false},   // null: no output device
 "mic":{"volume":0.8,"muted":false},       // null: no input device
 "defaults":{"output":"<deviceId>","input":"<deviceId>"},   // each can be null
 "devices":[{"id":"<deviceId>","name":"Speakers (Realtek)","flow":"output",
             "spatial":{                    // null: none, as for every input
               "format":"<formatId>",       // null: off
               "formats":[{"id":"<formatId>","name":"Windows Sonic for Headphones"}]}}],
 "apps":[{"id":"a1f3…","name":"Spotify","volume":0.5,"muted":false,"active":true,
          "route":null,                     // null: follows the default
          "iconRev":"9c2e"}]}               // null: no icon

// Changes. Only the fields that changed are present. seq rises by one each time.
// origin is the request that caused the change, or null if it was made on the PC.
{"type":"masterChanged","seq":121,"volume":0.6,"origin":{"client":"c7","req":41}}
{"type":"micChanged","seq":122,"muted":true,"origin":null}
{"type":"appChanged","seq":123,"id":"a1f3…","route":"<deviceId>","origin":null}
{"type":"appAdded","seq":124,"app":{ /* as in snapshot */ },"origin":null}
{"type":"appRemoved","seq":125,"id":"a1f3…","origin":null}
{"type":"devicesChanged","seq":126,"devices":[…],"defaults":{…},"origin":null}

// Up to 30 a second. No seq, safe to drop. Sent only when a value changed.
{"type":"peaks","master":0.41,"mic":0.02,"apps":{"a1f3…":0.33}}

// What can be played or paused, right after the first snapshot and on every
// change. No seq: the list is always whole. The one Windows itself would
// control comes first.
{"type":"media","players":[{"id":"9b1c…","name":"Spotify","title":"…","artist":"…",
  "playing":true,"canPlayPause":true,"canNext":true,"canPrevious":false,
  "art":"5d20…"}]}                         // null: no cover

// The change itself always arrives before its ack. req is null in an error if
// the server could not tell which request was at fault.
{"type":"ack","req":42}
{"type":"error","req":43,"code":"DEVICE_NOT_FOUND","message":"That device is not connected."}
```

## Client to server

```jsonc
{"type":"hello","protocol":1,"clientName":"Tablet"}          // must be first
{"type":"setMaster","req":41,"volume":0.6}                   // volume, muted or both
{"type":"setMic","req":42,"muted":true}
{"type":"setApp","req":43,"id":"a1f3…","volume":0.4}
{"type":"routeApp","req":44,"id":"a1f3…","deviceId":"<id>"}  // null: follow the default
{"type":"setDefaultDevice","req":45,"flow":"output","deviceId":"<id>","communications":false}
{"type":"setSpatialSound","req":46,"deviceId":"<id>","format":"<formatId>"}   // null: off
{"type":"showApp","req":47,"id":"a1f3…"}                     // bring its window to the front
{"type":"media","req":48,"player":"9b1c…","action":"pause"}  // play, pause, next or previous
{"type":"setMeters","enabled":false}                         // meters start switched on
{"type":"resync"}
```

Error codes: `BAD_REQUEST`, `UNSUPPORTED_PROTOCOL`, `APP_NOT_FOUND`, `DEVICE_NOT_FOUND`, `ROUTING_UNSUPPORTED`, `ROUTING_FAILED`, `SPATIAL_REFUSED`, `SHOW_FAILED`, `PLAYER_NOT_FOUND`, `MEDIA_REFUSED`, `ACCESS_DENIED`, `INTERNAL`.

## Rules for clients

- **App peaks are measured before the app's fader.** Multiply by the app's volume, or by zero when muted, to show what is heard. An app missing from `apps` is silent.
- **`active` flickers.** It turns false for a moment when an app changes device or skips a track. Do not hide a strip because of it.
- **When `defaults.output` or `defaults.input` turns null,** treat `master` or `mic` as null too. No separate message says so.
- **A `route` may name a device missing from `devices`.** The app is pinned to something unplugged. Show it as unavailable.
- **While a finger is on a fader,** ignore volume changes for it. After release, take the server's value once the last request is acknowledged.
- **If `seq` skips a number,** send `resync`. The server skips one on purpose after recovering from a crash.
- **The server pings every 5 seconds** and drops a client after 15 seconds of silence.
- **Say `hello` within 5 seconds.** A wrong first message or protocol version gets an error, then the server hangs up.

## Apps

Sessions are grouped by program file, so all of Chrome is one strip. `id` is a hash of the file's path and survives restarts. It changes if the program moves, which includes Discord updates. System sounds has the ID `system-sounds` and cannot be routed.

## Limits of routing

- An app that opens a specific device itself ignores the route.
- Windows remembers an app's volume separately for each device. Moving an app can therefore change its volume, and the server reports the new value.
- Older playback APIs such as `PlaySound` keep their device until playback restarts. Streams opened on the default device move while playing.

## Spatial sound

- It belongs to an output device, not to an app. A change arrives as `devicesChanged`, also when it was made on the PC.
- `spatial` was added after the first release. A server without it leaves the field out, which means the same as null.
- `formats` is what the device can use, not what is paid for. Windows only tells when a format is chosen: without a licence the answer is `SPATIAL_REFUSED`, and nothing changes.
- `format` can be an ID missing from `formats`, if Windows gains a format this server does not know.

## Showing an app

- The frontmost window of the program is used, restored if it was minimized. A sound from a helper program shows the window of the program that started it.
- A program without a window, such as one hidden in the system tray, is opened again. Most answer by showing themselves.
- System sounds cannot be shown. Windows also refuses while the PC is locked. Both are `SHOW_FAILED`.

## Media

- Players come from the same Windows service as the media buttons in Quick Settings. A program that does not report to it is not listed.
- A player is not tied to an app strip: Windows names players and audio sessions differently.
- `media`, `showApp` and `showApps` came with version 1.2. Ignore message types you do not know.

## Discovery

The server announces `_pcmixer._tcp.local.` over mDNS, on adapters that have a router behind them. The TXT record holds `id` (the `serverId`), `v` (the protocol version) and `name`. Recognise a paired PC by `id`, because its address can change.
