//! App icons as PNG files, read from Windows on first use and then kept.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use image::{ImageFormat, RgbaImage};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
use windows_core::{HSTRING, Owned};

use crate::model::Program;

/// Sharp on a high-density tablet without being heavy to send.
const SIZE_PX: i32 = 192;

type Png = Arc<[u8]>;

#[derive(Default)]
pub struct IconStore {
    /// By icon revision. `None` remembers that Windows has no icon.
    cache: Mutex<HashMap<String, Option<Png>>>,
}

impl IconStore {
    /// `None` when Windows has no icon for the program.
    pub async fn get(&self, rev: &str, program: Program) -> Option<Png> {
        if let Some(known) = self.lock().get(rev) {
            return known.clone();
        }
        // The shell can take a while and wants a thread of its own kind.
        let icon = tokio::task::spawn_blocking(move || load(&program)).await.ok().flatten();
        self.lock().insert(rev.to_owned(), icon.clone());
        icon
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Option<Png>>> {
        self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn load(program: &Program) -> Option<Png> {
    // SAFETY: balanced below. `shell_icon` releases its COM objects first.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()? };
    let store = program.store_id.as_ref().map(|id| format!(r"shell:AppsFolder\{id}"));
    let icon = store
        .iter()
        .chain([&program.path])
        .find_map(|source| shell_icon(source).inspect_err(|error| tracing::debug!(%error, source, "no icon")).ok());
    // SAFETY: balances the successful call above.
    unsafe { CoUninitialize() };

    let mut png = Vec::new();
    icon?.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).ok()?;
    Some(png.into())
}

fn shell_icon(source: &str) -> windows_core::Result<RgbaImage> {
    // SAFETY: COM is initialised by `load`. `Owned` frees the bitmap.
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(source), None)?;
        let bitmap = Owned::new(item.GetImage(SIZE { cx: SIZE_PX, cy: SIZE_PX }, SIIGBF_ICONONLY)?);
        read_bitmap(*bitmap).ok_or_else(windows_core::Error::from_thread)
    }
}

/// SAFETY: `bitmap` must be a live bitmap.
unsafe fn read_bitmap(bitmap: HBITMAP) -> Option<RgbaImage> {
    let mut info = BITMAP::default();
    // SAFETY: the sizes passed match the structs and the buffer they describe.
    unsafe {
        let read = GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast::<c_void>()));
        if read == 0 {
            return None;
        }
        let (width, height) = (u32::try_from(info.bmWidth).ok()?, u32::try_from(info.bmHeight).ok()?);
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: info.bmWidth,
                // Negative asks for the top row first.
                biHeight: -info.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let screen = GetDC(None);
        let rows = GetDIBits(screen, bitmap, 0, height, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if rows as u32 != height {
            return None;
        }
        to_rgba(&mut pixels);
        RgbaImage::from_raw(width, height, pixels)
    }
}

/// Windows gives blue first, with colours already multiplied by alpha.
/// PNG wants red first and plain colours.
fn to_rgba(pixels: &mut [u8]) {
    // An old icon without an alpha channel reads as fully transparent.
    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        match pixel[3] {
            _ if !has_alpha => pixel[3] = 255,
            0 | 255 => {}
            alpha => {
                for colour in &mut pixel[..3] {
                    *colour = (u32::from(*colour) * 255 / u32::from(alpha)).min(255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_colours_and_undoes_alpha() {
        let mut pixels = [10, 20, 30, 255, 50, 25, 0, 128, 0, 0, 0, 0];
        to_rgba(&mut pixels);
        assert_eq!(pixels, [30, 20, 10, 255, 0, 49, 99, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn an_icon_without_alpha_is_opaque() {
        let mut pixels = [1, 2, 3, 0, 4, 5, 6, 0];
        to_rgba(&mut pixels);
        assert_eq!(pixels, [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn reads_the_icon_of_a_real_program() {
        let path = format!(r"{}\explorer.exe", std::env::var("WINDIR").unwrap());
        let png = load(&Program { path, store_id: None }).unwrap();
        let icon = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(icon.dimensions(), (SIZE_PX as u32, SIZE_PX as u32));
        assert!(icon.pixels().any(|p| p[3] == 255) && icon.pixels().any(|p| p[3] == 0));
    }
}
