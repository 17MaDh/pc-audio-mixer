//! Brings a program's window to the front of the PC's screen.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
    ShowWindowAsync, WS_EX_TOOLWINDOW,
};
use windows_core::{BOOL, HSTRING, Owned, w};

use crate::audio::process::Process;
use crate::model::{Failure, Program};

/// Its windows are folders and the desktop, never the program it started.
const SHELL: &str = "explorer.exe";
/// Far more than any real program nests.
const MAX_ANCESTORS: usize = 16;

/// Shows the program's window. A program that hides in the system tray has
/// none, so it is opened again, which such programs answer by showing it.
/// Blocks for a moment.
pub fn show(program: &Program) -> Result<(), Failure> {
    let table = processes();
    let own: Vec<u32> = table
        .iter()
        .filter(|(_, entry)| program.path.to_lowercase().ends_with(&format!(r"\{}", entry.name)))
        .map(|(pid, _)| *pid)
        .filter(|pid| path_of(*pid).is_some_and(|path| path.eq_ignore_ascii_case(&program.path)))
        .collect();
    let windows = windows();
    // The sound can come from a helper program without a window of its own.
    let ancestors = ancestors(&own, &table);
    let found = pick(&windows, &own.iter().copied().collect())
        .or_else(|| ancestors.iter().find_map(|pid| pick(&windows, &HashSet::from([*pid]))));
    match found {
        Some(window) => bring_forward(window),
        None => {
            let parents: Vec<String> = ancestors.iter().filter_map(|pid| path_of(*pid)).collect();
            open(program, &parents)
        }
    }
}

struct Entry {
    parent: u32,
    /// Lower case file name.
    name: String,
}

fn processes() -> HashMap<u32, Entry> {
    let mut table = HashMap::new();
    // SAFETY: `entry` has its size set, and `Owned` closes the snapshot.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return table };
        let snapshot = Owned::new(snapshot);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(*snapshot, &mut entry).is_ok();
        while more {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            table.insert(entry.th32ProcessID, Entry { parent: entry.th32ParentProcessID, name });
            more = Process32NextW(*snapshot, &mut entry).is_ok();
        }
    }
    table
}

fn path_of(pid: u32) -> Option<String> {
    Process::open(pid).ok()?.path().ok()
}

/// The programs that started these ones, nearest first.
fn ancestors(pids: &[u32], table: &HashMap<u32, Entry>) -> Vec<u32> {
    let mut found = Vec::new();
    for pid in pids {
        let mut child = *pid;
        for _ in 0..MAX_ANCESTORS {
            let Some(parent) = table.get(&child).map(|entry| entry.parent) else { break };
            let is_shell = table.get(&parent).is_none_or(|entry| entry.name == SHELL);
            // Windows reuses the ID of a parent that has quit.
            if is_shell || !started_before(parent, child) {
                break;
            }
            if !pids.contains(&parent) && !found.contains(&parent) {
                found.push(parent);
            }
            child = parent;
        }
    }
    found
}

fn started_before(parent: u32, child: u32) -> bool {
    let started = |pid| Process::open(pid).ok()?.started().ok();
    matches!((started(parent), started(child)), (Some(parent), Some(child)) if parent <= child)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    OnScreen,
    Minimized,
    /// On another virtual desktop.
    Elsewhere,
}

struct Window {
    handle: HWND,
    pid: u32,
    place: Place,
}

/// The windows a person would recognise as such, frontmost first.
fn windows() -> Vec<Window> {
    unsafe extern "system" fn add(handle: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector passed to EnumWindows below, which does
        // not return before the last call to this function.
        let list = unsafe { &mut *(list.0 as *mut Vec<Window>) };
        list.extend(inspect(handle));
        true.into()
    }
    let mut list: Vec<Window> = Vec::new();
    // SAFETY: see `add`.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut list as isize)) };
    list
}

fn inspect(handle: HWND) -> Option<Window> {
    // SAFETY: these only read, and fail harmlessly if the window has closed.
    unsafe {
        let is_tool = GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        let is_owned = GetWindow(handle, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        if !IsWindowVisible(handle).as_bool() || is_tool || is_owned || GetWindowTextLengthW(handle) == 0 {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(handle, Some(&mut pid));
        let mut cloaked = 0u32;
        let size = size_of::<u32>() as u32;
        let _ = DwmGetWindowAttribute(handle, DWMWA_CLOAKED, (&raw mut cloaked).cast::<c_void>(), size);
        let place = match () {
            _ if cloaked != 0 => Place::Elsewhere,
            _ if IsIconic(handle).as_bool() => Place::Minimized,
            _ => Place::OnScreen,
        };
        Some(Window { handle, pid, place })
    }
}

/// The frontmost window of these processes, preferring one on the screen.
fn pick(windows: &[Window], pids: &HashSet<u32>) -> Option<HWND> {
    // `min_by_key` keeps the first of equals.
    windows.iter().filter(|window| pids.contains(&window.pid)).min_by_key(|window| window.place).map(|w| w.handle)
}

fn bring_forward(window: HWND) -> Result<(), Failure> {
    allow_foreground();
    // SAFETY: both fail harmlessly if the window has closed.
    let accepted = unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        SetForegroundWindow(window).as_bool() || GetForegroundWindow() == window
    };
    if accepted {
        Ok(())
    } else {
        Err(Failure::new("SHOW_FAILED", "Windows did not allow showing this app. The PC may be locked."))
    }
}

/// Windows lets only the program that got the last input choose the window in
/// front. An empty mouse event, which moves and clicks nothing, makes that us.
fn allow_foreground() {
    let nothing = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
    // SAFETY: one valid input of the stated size.
    unsafe { SendInput(&[nothing], size_of::<INPUT>() as i32) };
}

fn open(program: &Program, parents: &[String]) -> Result<(), Failure> {
    let no_window = || Failure::new("SHOW_FAILED", "This app has no window to show.");
    let (target, folder) = match &program.store_id {
        Some(id) => (format!(r"shell:AppsFolder\{id}"), None),
        None => {
            let path = main_program(&program.path, parents);
            // Parts of Windows are not meant to be opened by hand.
            if std::env::var("WINDIR").is_ok_and(|windows| is_inside(path, &windows)) {
                return Err(no_window());
            }
            (path.to_owned(), Path::new(path).parent().map(|folder| HSTRING::from(folder.as_os_str())))
        }
    };
    allow_foreground();
    // SAFETY: every string outlives the call, and COM, which some programs
    // need to open, is balanced.
    let result = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let folder = folder.unwrap_or_default();
        let result = ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, &folder, SW_SHOWNORMAL);
        if com.is_ok() {
            CoUninitialize();
        }
        result
    };
    // Above 32 means it worked, for reasons of history.
    if result.0 as usize > 32 { Ok(()) } else { Err(no_window()) }
}

/// A helper such as `steamwebhelper.exe` lies in the folder of the program that
/// starts it. That one is what a person would open.
fn main_program<'a>(path: &'a str, parents: &'a [String]) -> &'a str {
    let owns = |parent: &&String| {
        Path::new(parent.as_str()).parent().is_some_and(|folder| is_inside(path, &folder.to_string_lossy()))
    };
    parents.iter().rfind(owns).map_or(path, String::as_str)
}

fn is_inside(path: &str, folder: &str) -> bool {
    Path::new(&path.to_lowercase()).starts_with(folder.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(handle: usize, pid: u32, place: Place) -> Window {
        Window { handle: HWND(handle as *mut c_void), pid, place }
    }

    #[test]
    fn prefers_the_frontmost_window_on_the_screen() {
        let list = [
            window(1, 9, Place::OnScreen),
            window(2, 5, Place::Elsewhere),
            window(3, 5, Place::Minimized),
            window(4, 5, Place::OnScreen),
            window(5, 5, Place::OnScreen),
        ];
        let handle = |count: usize| pick(&list[..count], &HashSet::from([5])).map(|w| w.0 as usize);
        assert_eq!(handle(1), None);
        assert_eq!(handle(2), Some(2));
        assert_eq!(handle(3), Some(3));
        assert_eq!(handle(5), Some(4));
    }

    #[test]
    fn a_helper_opens_the_program_it_belongs_to() {
        let helper = r"C:\Games\Steam\bin\cef\steamwebhelper.exe";
        let parents = [r"c:\games\steam\steam.exe".to_owned(), r"C:\Other\launcher.exe".to_owned()];
        assert_eq!(main_program(helper, &parents), parents[0]);
        assert_eq!(main_program(r"C:\Apps\Player.exe", &parents), r"C:\Apps\Player.exe");
        assert!(!is_inside(r"C:\Games\Steamy\a.exe", r"C:\Games\Steam"));
    }

    #[test]
    fn finds_the_program_that_started_this_one() {
        let table = processes();
        let me = std::process::id();
        let parent = table[&me].parent;
        if table.get(&parent).is_some_and(|entry| entry.name != SHELL) && Process::open(parent).is_ok() {
            assert_eq!(ancestors(&[me], &table).first(), Some(&parent));
        }
    }
}
