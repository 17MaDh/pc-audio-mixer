<p align="center">
  <img src="docs/images/banner.png" alt="PC Audio Mixer: turn your Android tablet into a hands-on mixer for your Windows PC" width="100%">
</p>

<p align="center">
  <a href="https://github.com/17MaDh/pc-audio-mixer/releases/latest/download/pc-audio-mixer.exe"><b>Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/17MaDh/pc-audio-mixer/releases/latest/download/PC-Mixer.apk"><b>Download for Android</b></a>
  &nbsp;·&nbsp;
  <a href="#get-started">Get started</a>
  &nbsp;·&nbsp;
  <a href="#for-developers">For developers</a>
</p>

Turn down the game without leaving it. Send music to the speakers and voice chat to your headset. PC Audio Mixer puts every sound on your Windows PC on its own fader, on a tablet next to your keyboard.

<p align="center">
  <img src="docs/images/mixer.png" alt="The mixer on a tablet: a master strip, one strip per app and a microphone strip, each with a fader, a live level meter, a mute button and a device picker" width="100%">
</p>

<p align="center"><sub>The real app, shown with demo apps and devices.</sub></p>

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/faders.png" alt="Faders with live level meters for a game, music and streaming" width="100%">
      <h3>A fader for every app</h3>
      Volume, mute and a live level meter for each app, the whole PC and the microphone. Drag a fader, or double-tap it to type an exact value.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/routing.png" alt="A menu that sends one app to the headphones, speakers or TV" width="100%">
      <h3>Send any app anywhere</h3>
      Play music on the speakers, a film on the TV and everything else on your headphones. You can switch the PC's default output and microphone too.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/media.png" alt="The media bar: a cover, the song title and artist, and buttons for previous, pause and next" width="100%">
      <h3>Control the music</h3>
      See what is playing and pause, play or skip it. If several apps are playing, pick the one to control.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/themes.png" alt="The mixer in four themes: Midnight, Sand, Mint and Neon" width="100%">
      <h3>Twelve themes</h3>
      From true black for OLED screens to bright and sandy ones. You can also put the device buttons above the app icons or below the faders.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/spatial.png" alt="A menu with Off, Windows Sonic, Dolby Atmos and DTS" width="100%">
      <h3>Spatial sound in one tap</h3>
      Switch between Windows Sonic, Dolby Atmos and DTS without opening Windows settings. Dolby and DTS need their own licence on the PC.
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/oled.png" alt="Settings: place of the device buttons, keep screen on, move the picture slightly, dim when not touched" width="100%">
      <h3>Made to stay on</h3>
      Automatic dimming and a tiny picture shift look after OLED screens. The first touch only wakes the screen, so it never moves a fader.
    </td>
  </tr>
</table>

**And also**

- **Tap an app's icon** and its window comes to the front on the PC, even if it was minimized or hidden in the system tray.
- **Always in sync.** Change something on the PC and the tablet follows. Several tablets can be connected at once.
- **Reconnects by itself** after sleep, a restart or lost Wi-Fi, even if the PC gets a new address.
- **Light on the PC.** A single 4.9 MB program in the system tray, using about 5 MB of memory while idle.
- **Private.** No account, no cloud, no ads. The tablet talks straight to your PC, and only after you pair it.

## Get started

You need a PC with Windows 11 and a tablet with Android 10 or later, both on the same network.

1. **On the PC,** download [`pc-audio-mixer.exe`](https://github.com/17MaDh/pc-audio-mixer/releases/latest/download/pc-audio-mixer.exe) and open it. Allow it through Windows Firewall when asked. It lives in the system tray, near the clock.
2. **On the tablet,** download [`PC-Mixer.apk`](https://github.com/17MaDh/pc-audio-mixer/releases/latest/download/PC-Mixer.apk), open it and allow the installation.
3. **Pair them:** click the tray icon and scan the QR code with the tablet's camera, or type the 6-digit code.

> [!NOTE]
> The PC program is not code-signed, so Windows SmartScreen may warn about it.

### Good to know

- Some apps choose their own output device and ignore the one you pick.
- The media buttons work with apps that show up in Windows' own media controls. Not all of them can skip.
- To update from an older version, replace the PC program and install the new APK over the old one. Pairing and settings are kept.
- The connection is paired but not encrypted, so use it on a network you trust.

## For developers

| Folder | Contents |
|---|---|
| [`windows-server/`](windows-server) | The Windows tray program, in Rust |
| [`android-app/`](android-app) | The tablet app, in Kotlin with Jetpack Compose |
| [`docs/protocol.md`](docs/protocol.md) | How the two talk: JSON over a WebSocket |

### Building and running the server

From `windows-server/`:

```powershell
cargo build --release
```

Then open `target\release\pc-audio-mixer.exe`. It lives in the system tray. Click the icon for the QR code, or right-click it for the menu.

- Settings are in `%APPDATA%\pc-audio-mixer\config.json`, next to `server.log`. The port is 47800 unless changed there.
- Windows Firewall must allow the program on the kind of network the PC is on (private or public).
- `--config-dir <folder>` uses other settings, for testing.

### Building and installing the app

It needs JDK 21 and the Android SDK (platform 37.1, build-tools 36.0.0). `android-app/local.properties` holds the SDK path. From `android-app/`:

```powershell
$env:JAVA_HOME = "C:\path\to\jdk"
.\gradlew.bat assembleRelease
C:\path\to\android-sdk\platform-tools\adb.exe install -r app\build\outputs\apk\release\app-release.apk
```

- The tablet needs Android 10 or later, and USB debugging switched on to install this way.
- The app is signed with this PC's debug key. Building it on another PC means uninstalling the old copy first.
- It targets Android 16 (API 36). From 37 on, Android asks before an app may use the local network, so raise it together with that permission request.

### Testing

```powershell
cargo test
cargo test -- --include-ignored
cargo clippy --all-targets
```

The second command also runs tests that need two output devices. They play the bundled `test_tone` and `test_player` programs, which are silent or too quiet to hear, bring the player's window to the front for a moment, and briefly switch the spatial sound of an output that is not the default.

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

[MIT](LICENSE). The libraries inside both apps are listed in `THIRD-PARTY-NOTICES.txt` in each release.
