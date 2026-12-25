//! The small window with the QR code. It belongs to the main thread.

use std::cell::Cell;
use std::sync::Arc;

use qrcode::{Color, QrCode};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, HDC, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, RegisterClassExW, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_NCCREATE,
    WM_NCDESTROY, WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_SYSMENU,
};
use windows_core::{HSTRING, PCWSTR, w};

use crate::discovery;
use crate::server::Server;
use crate::server::pairing::Status;

const CLASS: PCWSTR = w!("PcAudioMixerPairing");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0);
/// Size of the drawing area at 100% scaling. Everything below is in this scale.
const WIDTH: i32 = 380;
const HEIGHT: i32 = 540;
const QR_TOP: i32 = 88;
const QR_SIZE: i32 = 248;

const WHITE: COLORREF = COLORREF(0x00FF_FFFF);
const BLACK: COLORREF = COLORREF(0x0000_0000);
const GREY: COLORREF = COLORREF(0x0059_5959);
/// Dark enough to read on white. The byte order is blue, green, red.
const GREEN: COLORREF = COLORREF(0x0032_7A10);

thread_local! {
    static OPEN: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// Opens the window, or brings it to the front, with a fresh code.
pub fn show(server: &Arc<Server>) -> windows_core::Result<()> {
    server.pairing.open();
    if let Some(window) = OPEN.get() {
        // SAFETY: `OPEN` is cleared when the window is destroyed.
        unsafe {
            let _ = InvalidateRect(Some(window), None, false);
            let _ = SetForegroundWindow(window);
        }
        return Ok(());
    }
    // SAFETY: the strings and structs outlive the calls that use them. The
    // window owns the boxed `Arc` and frees it in WM_NCDESTROY.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        // Fails harmlessly the second time: the class already exists.
        RegisterClassExW(&class);

        let dpi = GetDpiForSystem();
        let size = window_size(dpi)?;
        let owner = Box::into_raw(Box::new(server.clone()));
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            w!("PC Audio Mixer"),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            size.right - size.left,
            size.bottom - size.top,
            None,
            None,
            Some(instance.into()),
            Some(owner.cast_const().cast()),
        )?;
        OPEN.set(Some(window));
        // Keeps the countdown moving and notices when a tablet has paired.
        SetTimer(Some(window), 1, 500, None);
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(window);
    }
    Ok(())
}

fn window_size(dpi: u32) -> windows_core::Result<RECT> {
    let mut size = RECT { left: 0, top: 0, right: scale(WIDTH, dpi), bottom: scale(HEIGHT, dpi) };
    // SAFETY: `size` is a live struct.
    unsafe { AdjustWindowRectExForDpi(&mut size, STYLE, false, WINDOW_EX_STYLE::default(), dpi)? };
    Ok(size)
}

fn scale(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window and the parameters each
    // message documents. GWLP_USERDATA holds null or the box made in `show`.
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
            return DefWindowProcW(window, message, wparam, lparam);
        }
        let owner = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Arc<Server>;
        let Some(server) = owner.as_ref() else { return DefWindowProcW(window, message, wparam, lparam) };

        match message {
            WM_TIMER => {
                let _ = InvalidateRect(Some(window), None, false);
            }
            // The whole window is painted, so erasing first would only flicker.
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => paint(window, server),
            WM_LBUTTONUP => {
                if server.pairing.status() == Status::Expired {
                    server.pairing.open();
                    let _ = InvalidateRect(Some(window), None, false);
                }
            }
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
                let _ = DestroyWindow(window);
            }
            WM_DPICHANGED => {
                let to = &*(lparam.0 as *const RECT);
                let (width, height) = (to.right - to.left, to.bottom - to.top);
                let _ = SetWindowPos(window, None, to.left, to.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_DESTROY => {
                server.pairing.close();
                OPEN.set(None);
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(owner));
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// SAFETY: `window` must be live, and this must be its WM_PAINT.
unsafe fn paint(window: HWND, server: &Server) {
    // SAFETY: every GDI object made here is freed here.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let screen = BeginPaint(window, &mut paint);
        let mut area = RECT::default();
        let _ = GetClientRect(window, &mut area);

        // Draw off screen and copy once, so the countdown does not flicker.
        let buffer = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, area.right, area.bottom);
        let previous = SelectObject(buffer, bitmap.into());
        let canvas = Canvas { dc: buffer, dpi: GetDpiForWindow(window) };
        canvas.fill(area, WHITE);
        draw(&canvas, server);
        let _ = BitBlt(screen, 0, 0, area.right, area.bottom, Some(buffer), 0, 0, SRCCOPY);

        SelectObject(buffer, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(buffer);
        let _ = EndPaint(window, &paint);
    }
}

fn draw(canvas: &Canvas, server: &Server) {
    let address = discovery::local_address().map(|ip| ip.to_string());
    let port = server.config.port();
    match server.pairing.status() {
        Status::Waiting { code, remaining } => {
            canvas.text(20, 21, true, BLACK, "Pair your tablet");
            canvas.text(54, 14, false, GREY, "Scan this with the tablet's camera");
            if let Some(address) = &address {
                canvas.qr(&format!("pcmixer://pair?v=1&host={address}&port={port}&code={code}"));
            } else {
                canvas.text(180, 16, false, BLACK, "This PC is not connected to a network.");
            }
            canvas.text(350, 14, false, GREY, "Or type this code in the app");
            canvas.text(370, 38, true, BLACK, &format!("{} {}", &code[..3], &code[3..]));
            let seconds = remaining.as_secs();
            canvas.text(422, 14, false, GREY, &format!("Valid for {}:{:02}", seconds / 60, seconds % 60));
        }
        Status::Paired { name } => {
            canvas.text(180, 26, true, GREEN, "Paired");
            canvas.text(222, 16, false, BLACK, &format!("{name} can now control this PC's audio."));
            canvas.text(290, 14, false, GREY, "You can close this window.");
        }
        Status::Expired | Status::Closed => {
            canvas.text(180, 21, true, BLACK, "This code is no longer valid");
            canvas.text(218, 16, false, GREY, "Click here for a new one.");
        }
    }
    canvas.text(470, 14, false, GREY, &format!("This PC: {}", server.name));
    if let Some(address) = address {
        canvas.text(492, 14, false, GREY, &format!("Address: {address}    Port: {port}"));
    }
}

struct Canvas {
    dc: HDC,
    dpi: u32,
}

impl Canvas {
    fn fill(&self, area: RECT, colour: COLORREF) {
        // SAFETY: `dc` is live and the brush is freed.
        unsafe {
            let brush = CreateSolidBrush(colour);
            FillRect(self.dc, &area, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// Centred text, wrapped if it is too wide.
    fn text(&self, top: i32, size: i32, bold: bool, colour: COLORREF, text: &str) {
        let mut text: Vec<u16> = HSTRING::from(text).to_vec();
        let mut area = RECT {
            left: scale(20, self.dpi),
            top: scale(top, self.dpi),
            right: scale(WIDTH - 20, self.dpi),
            bottom: scale(HEIGHT, self.dpi),
        };
        // SAFETY: `dc` is live, and the font is deselected before it is freed.
        unsafe {
            let font = CreateFontW(
                -scale(size, self.dpi),
                0,
                0,
                0,
                if bold { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let previous = SelectObject(self.dc, font.into());
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, colour);
            DrawTextW(self.dc, &mut text, &mut area, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(self.dc, previous);
            let _ = DeleteObject(font.into());
        }
    }

    fn qr(&self, content: &str) {
        let Ok(code) = QrCode::new(content) else { return };
        let modules = code.width() as i32;
        // Whole pixels per module keep the edges sharp for the camera. The
        // white window around it is the required quiet zone.
        let module = (scale(QR_SIZE, self.dpi) / modules).max(1);
        let left = (scale(WIDTH, self.dpi) - module * modules) / 2;
        let top = scale(QR_TOP, self.dpi);
        for (index, colour) in code.to_colors().into_iter().enumerate() {
            if colour == Color::Dark {
                let (x, y) = (index as i32 % modules, index as i32 / modules);
                let (left, top) = (left + x * module, top + y * module);
                self.fill(RECT { left, top, right: left + module, bottom: top + module }, BLACK);
            }
        }
    }
}
