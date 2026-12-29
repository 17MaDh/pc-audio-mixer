//! A music player with a window, so media control can be tested without a real
//! one. It "plays" two silent tracks and starts minimized.
//!
//! Usage: `test_player [seconds]`

use std::time::{Duration, Instant};

use windows::Media::Core::MediaSource;
use windows::Media::MediaPlaybackType;
use windows::Media::Playback::{MediaPlaybackItem, MediaPlaybackList, MediaPlayer};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
    SW_SHOWMINNOACTIVE, ShowWindow, WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows_core::{HSTRING, w};

const RATE: u32 = 8_000;

fn main() -> windows_core::Result<()> {
    let seconds = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(30);
    // SAFETY: first COM call of the thread, which lives as long as the process.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let list = MediaPlaybackList::new()?;
    for (title, shade) in [("First track", 80), ("Second track", 160)] {
        list.Items()?.Append(&track(title, shade)?)?;
    }
    let player = MediaPlayer::new()?;
    player.SetSource(&list)?;
    player.Play()?;
    println!("playing, pid {}", std::process::id());

    // SAFETY: an ordinary window, used only by this thread.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(window), lpszClassName: w!("TestPlayer"), ..Default::default() };
        RegisterClassW(&class);
        let handle = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("Test player"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            320,
            160,
            None,
            None,
            None,
            None,
        )?;
        let _ = ShowWindow(handle, SW_SHOWMINNOACTIVE);
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut message = MSG::default();
        while Instant::now() < end {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

unsafe extern "system" fn window(handle: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: passes on what Windows gave.
    unsafe { DefWindowProcW(handle, message, w, l) }
}

fn track(title: &str, shade: u8) -> windows_core::Result<MediaPlaybackItem> {
    let source = MediaSource::CreateFromStream(&stream(&silence())?, &HSTRING::from("audio/wav"))?;
    let item = MediaPlaybackItem::Create(&source)?;
    let shown = item.GetDisplayProperties()?;
    shown.SetType(MediaPlaybackType::Music)?;
    shown.MusicProperties()?.SetTitle(&HSTRING::from(title))?;
    shown.MusicProperties()?.SetArtist(&HSTRING::from("Nobody"))?;
    let mut cover = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(64, 64, image::Rgb([shade; 3])).write_to(&mut cover, image::ImageFormat::Png).unwrap();
    shown.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream(cover.get_ref())?)?)?;
    item.ApplyDisplayProperties(&shown)?;
    Ok(item)
}

fn stream(bytes: &[u8]) -> windows_core::Result<InMemoryRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    Ok(stream)
}

/// A minute of silence as a WAV file: 8-bit mono, where 128 is silent.
fn silence() -> Vec<u8> {
    let samples = RATE * 60;
    let mut wav = Vec::with_capacity(44 + samples as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + samples).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(8u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(samples.to_le_bytes());
    wav.resize(44 + samples as usize, 128);
    wav
}
