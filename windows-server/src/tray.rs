//! The system tray icon and its menu. Runs the main thread's message loop.

use std::sync::Arc;

use muda::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
    MB_YESNO, MSG, MessageBoxW, TranslateMessage,
};
use windows_core::{HSTRING, w};

use crate::server::Server;
use crate::{autostart, pair_window};

/// Shows the tray icon until the user picks Exit.
pub fn run(server: &Arc<Server>) -> anyhow::Result<()> {
    let show = MenuItem::new("Show connection info and QR code", true, None);
    let start = CheckMenuItem::new("Start with Windows", true, autostart::is_enabled(), None);
    let forget = MenuItem::new("Forget paired devices...", true, None);
    let exit = MenuItem::new("Exit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&show, &start, &forget, &PredefinedMenuItem::separator(), &exit])?;

    let _tray = TrayIconBuilder::new()
        .with_tooltip(format!("PC Audio Mixer, port {}", server.config.port()))
        .with_icon(icon()?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;

    if server.config.is_new {
        report(pair_window::show(server), "The connection window could not be opened.");
    }

    let mut message = MSG::default();
    // SAFETY: a standard message loop on the thread that owns the windows.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        // Clicks are queued while a message is dispatched.
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == show.id() {
                report(pair_window::show(server), "The connection window could not be opened.");
            } else if event.id == start.id() {
                report(autostart::set_enabled(start.is_checked()), "This setting could not be changed.");
                start.set_checked(autostart::is_enabled());
            } else if event.id == forget.id() {
                forget_devices(server);
            } else if event.id == exit.id() {
                return Ok(());
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            let left_click = matches!(
                event,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            );
            if left_click {
                report(pair_window::show(server), "The connection window could not be opened.");
            }
        }
    }
    Ok(())
}

fn forget_devices(server: &Server) {
    let count = server.config.paired_count();
    if count == 0 {
        show_message("No devices are paired.", false);
        return;
    }
    let question = format!("Forget {count} paired device(s)? Each one has to pair again to control this PC.");
    // SAFETY: the strings outlive the call.
    let answer = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(question),
            w!("PC Audio Mixer"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    if answer == IDYES {
        report(server.config.forget_clients(), "The devices could not be forgotten.");
    }
}

fn report<E: std::fmt::Display>(result: Result<(), E>, problem: &str) {
    if let Err(error) = result {
        tracing::error!(%error, problem);
        show_message(&format!("{problem}\n\n{error}"), true);
    }
}

pub fn show_message(text: &str, is_error: bool) {
    let style = if is_error { MB_ICONERROR } else { MB_OK };
    // SAFETY: the strings outlive the call.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("PC Audio Mixer"), style | MB_SETFOREGROUND) };
}

/// Three mixer faders, drawn here so the program needs no image files.
fn icon() -> Result<Icon, tray_icon::BadIcon> {
    const SIZE: usize = 32;
    // Left edge of each track, and the top of its knob.
    const FADERS: [(usize, usize); 3] = [(4, 16), (13, 5), (22, 11)];
    let mut pixels = vec![0u8; SIZE * SIZE * 4];
    let mut fill = |x: usize, y: usize, width: usize, height: usize, colour: [u8; 4]| {
        for row in y..y + height {
            for column in x..x + width {
                let at = (row * SIZE + column) * 4;
                pixels[at..at + 4].copy_from_slice(&colour);
            }
        }
    };
    for (left, knob) in FADERS {
        // Mid grey and teal both show on light and dark taskbars.
        fill(left + 2, 2, 2, 28, [140, 140, 140, 255]);
        fill(left, knob, 6, 8, [0, 170, 160, 255]);
    }
    Icon::from_rgba(pixels, SIZE as u32, SIZE as u32)
}
