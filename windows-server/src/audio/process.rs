//! Turns a process ID into something a person recognises.

use std::ffi::c_void;
use std::path::Path;
use std::time::UNIX_EPOCH;

use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_core::{HSTRING, Owned, PWSTR, w};

/// An open process. While this is held, Windows cannot reuse the process ID.
pub struct Process(Owned<HANDLE>);

impl Process {
    pub fn open(pid: u32) -> windows_core::Result<Self> {
        // SAFETY: the handle is owned by `Owned`, which closes it.
        unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid)
                .map(|handle| Self(Owned::new(handle)))
        }
    }

    pub fn has_exited(&self) -> bool {
        // SAFETY: the handle is valid and has SYNCHRONIZE access.
        unsafe { WaitForSingleObject(*self.0, 0) == WAIT_OBJECT_0 }
    }

    /// When it started, in units that only compare with each other.
    pub fn started(&self) -> windows_core::Result<u64> {
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: the handle is valid and every pointer is to a live value.
        unsafe { GetProcessTimes(*self.0, &mut created, &mut exited, &mut kernel, &mut user)? };
        Ok(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
    }

    /// The ID of a Store app. `None` for ordinary programs.
    pub fn store_id(&self) -> Option<String> {
        let mut buffer = [0u16; 256];
        let mut len = buffer.len() as u32;
        // SAFETY: `len` is the buffer's capacity going in and the length,
        // with its closing null, coming out.
        let result = unsafe { GetApplicationUserModelId(*self.0, &mut len, Some(PWSTR(buffer.as_mut_ptr()))) };
        (result == ERROR_SUCCESS && len > 1).then(|| String::from_utf16_lossy(&buffer[..len as usize - 1]))
    }

    pub fn path(&self) -> windows_core::Result<String> {
        let mut buffer = vec![0u16; 32_768];
        let mut len = buffer.len() as u32;
        // SAFETY: `len` is the buffer's capacity going in and the length coming out.
        unsafe { QueryFullProcessImageNameW(*self.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len)? };
        Ok(String::from_utf16_lossy(&buffer[..len as usize]))
    }
}

/// Changes when the program is updated, so clients know to reload its icon.
/// Cheap on purpose: the icon itself is read only when a client asks.
pub fn icon_rev(path: &str) -> String {
    let stamp = std::fs::metadata(path)
        .ok()
        .and_then(|file| Some((file.len(), file.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())));
    app_id(&format!("{path}|{stamp:?}"))
}

/// A short ID that is the same every time this program runs.
pub fn app_id(path: &str) -> String {
    fingerprint(path.to_lowercase().bytes())
}

/// FNV-1a, because std's default hasher makes no promise across versions.
pub fn fingerprint(bytes: impl Iterator<Item = u8>) -> String {
    let hash = bytes
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{hash:016x}")
}

/// The program's own description ("Google Chrome"), or its file name.
pub fn display_name(path: &str) -> String {
    file_description(path).unwrap_or_else(|| {
        Path::new(path).file_stem().map_or_else(|| path.to_owned(), |stem| stem.to_string_lossy().into_owned())
    })
}

fn file_description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: every pointer VerQueryValueW returns points into `info`, which
    // outlives all uses, and comes with its length.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut info = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, info.as_mut_ptr().cast()).ok()?;

        let mut value: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(info.as_ptr().cast(), w!(r"\VarFileInfo\Translation"), &mut value, &mut len).as_bool()
            || len < 4
        {
            return None;
        }
        let [language, codepage] = value.cast::<[u16; 2]>().read_unaligned();
        let key = HSTRING::from(format!(r"\StringFileInfo\{language:04x}{codepage:04x}\FileDescription"));
        if !VerQueryValueW(info.as_ptr().cast(), &key, &mut value, &mut len).as_bool() || len == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(value.cast::<u16>(), len as usize));
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_ignores_case_and_tells_programs_apart() {
        assert_eq!(app_id(r"C:\Apps\A.exe"), app_id(r"c:\apps\a.EXE"));
        assert_ne!(app_id(r"C:\Apps\A.exe"), app_id(r"C:\Apps\B.exe"));
    }

    #[test]
    fn app_id_is_stable_across_builds() {
        // FNV-1a of "a". Changing it would orphan every client's saved strip.
        assert_eq!(app_id("a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn display_name_falls_back_to_the_file_name() {
        assert_eq!(display_name(r"C:\nowhere\My Game.exe"), "My Game");
    }

    #[test]
    fn reads_this_process() {
        let me = Process::open(std::process::id()).unwrap();
        assert!(!me.has_exited());
        assert!(me.path().unwrap().to_lowercase().ends_with(".exe"));
    }
}
