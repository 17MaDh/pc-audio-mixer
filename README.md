# PC Audio Mixer

Control this PC's audio from an Android tablet: volumes, mutes, live meters, default devices, spatial sound, and which device each app plays to.

| Folder | Contents | State |
|---|---|---|
| `windows-server/` | Rust tray program for Windows | Works |
| `android-app/` | Kotlin tablet app | Works |
| `docs/protocol.md` | How the two talk | Version 1 |

## Getting it

Download both files from the [latest release](https://github.com/17MaDh/pc-audio-mixer/releases/latest):

1. **PC, Windows 11:** open `pc-audio-mixer.exe`. Allow it through Windows Firewall when asked. It lives in the system tray, near the clock.
2. **Tablet, Android 10 or later:** open `PC-Mixer.apk` and allow the installation.
3. Click the tray icon and scan the QR code with the tablet's camera. Both must be on the same network.

The PC program is not signed, so Windows SmartScreen may warn about it.

## Building and running the server

From `windows-server/`:

```powershell
cargo build --release
```

Then open `target\release\pc-audio-mixer.exe`. It lives in the system tray. Click the icon for the QR code, or right-click it for the menu.

- Settings are in `%APPDATA%\pc-audio-mixer\config.json`, next to `server.log`. The port is 47800 unless changed there.
- Windows Firewall must allow the program on the kind of network the PC is on (private or public).
- `--config-dir <folder>` uses other settings, for testing.

## Building and installing the app

It needs JDK 21 and the Android SDK (platform 37.1, build-tools 36.0.0). `android-app/local.properties` holds the SDK path. From `android-app/`:

```powershell
$env:JAVA_HOME = "C:\path\to\jdk"
.\gradlew.bat assembleRelease
C:\path\to\android-sdk\platform-tools\adb.exe install -r app\build\outputs\apk\release\app-release.apk
```

- The tablet needs Android 10 or later, and USB debugging switched on to install this way.
- The app is signed with this PC's debug key. Building it on another PC means uninstalling the old copy first.
- It targets Android 16 (API 36). From 37 on, Android asks before an app may use the local network, so raise it together with that permission request.

## Testing

```powershell
cargo test
cargo test -- --include-ignored
cargo clippy --all-targets
```

The second command also runs tests that need two output devices. They play the bundled `test_tone` program, which is too quiet to hear, and briefly switch the spatial sound of an output that is not the default.

From `android-app/`, with `JAVA_HOME` set as above:

```powershell
.\gradlew.bat testDebugUnitTest lintDebug
```

`audio-cli` tries the audio engine without the network:

```powershell
cargo run --bin audio-cli -- apps
cargo run --bin audio-cli -- watch
cargo run --bin audio-cli -- route-test chrome headphones
cargo run --bin audio-cli -- spatial headphones sonic
```

Apps and devices can be given by part of their name. `route-test` needs the app to be playing. It moves the app, checks that it moved, and puts the original route back.

## Licence

[MIT](LICENSE)
