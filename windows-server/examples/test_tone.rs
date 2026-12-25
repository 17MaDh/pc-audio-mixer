//! Plays a pulsing 440 Hz tone, so routing can be tested without a real app.
//!
//! Usage: `test_tone [amplitude 0-1] [seconds]`. The default amplitude is too
//! quiet to hear but still moves the meters.
//!
//! It uses XAudio2 on the default device, like many games. Windows can move
//! such a stream while it plays. The older `PlaySound` stays where it started.

use std::time::Duration;

use windows::Win32::Media::Audio::XAudio2::{
    XAUDIO2_BUFFER, XAUDIO2_COMMIT_NOW, XAUDIO2_LOOP_INFINITE, XAUDIO2_USE_DEFAULT_PROCESSOR,
    XAudio2CreateWithVersionInfo,
};
use windows::Win32::Media::Audio::{AudioCategory_GameEffects, WAVE_FORMAT_PCM, WAVEFORMATEX};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows_core::PCWSTR;

const RATE: u32 = 48_000;
/// NTDDI_WIN10, the oldest version XAudio2 needs to know about here.
const WINDOWS_10: u32 = 0x0A00_0000;

fn main() -> windows_core::Result<()> {
    let mut args = std::env::args().skip(1);
    let amplitude: f32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0.01);
    let seconds: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(60);

    let samples = tone(amplitude.clamp(0.0, 1.0));
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let buffer = XAUDIO2_BUFFER {
        AudioBytes: (samples.len() * 2) as u32,
        pAudioData: samples.as_ptr().cast(),
        LoopCount: XAUDIO2_LOOP_INFINITE,
        ..Default::default()
    };
    // SAFETY: `samples` and `format` outlive playback, which ends with the process.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let mut engine = None;
        XAudio2CreateWithVersionInfo(&mut engine, 0, XAUDIO2_USE_DEFAULT_PROCESSOR, WINDOWS_10)?;
        let engine = engine.expect("set on success");
        let mut master = None;
        engine.CreateMasteringVoice(&mut master, 0, 0, 0, PCWSTR::null(), None, AudioCategory_GameEffects)?;
        let mut voice = None;
        engine.CreateSourceVoice(&mut voice, &format, 0, 2.0, None, None, None)?;
        let voice = voice.expect("set on success");
        voice.SubmitSourceBuffer(&buffer, None)?;
        voice.Start(0, XAUDIO2_COMMIT_NOW)?;
        println!("playing, pid {}", std::process::id());
        std::thread::sleep(Duration::from_secs(seconds));
        std::process::exit(0);
    }
}

/// One second of 16-bit mono sound. 440 whole waves, so it loops cleanly.
fn tone(amplitude: f32) -> Vec<i16> {
    let wave = |n: u32, hertz: f32| (n as f32 * hertz * std::f32::consts::TAU / RATE as f32).sin();
    (0..RATE).map(|n| (wave(n, 440.0) * (0.6 + 0.4 * wave(n, 3.0)) * amplitude * 32_767.0) as i16).collect()
}
