//! The "Start with Windows" setting, for the current user only.

use std::io;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "PC Audio Mixer";

fn command() -> io::Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}

/// False if the entry points at another copy of the program.
pub fn is_enabled() -> bool {
    let stored =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|key| key.get_value::<String, _>(VALUE));
    matches!((stored, command()), (Ok(stored), Ok(ours)) if stored.eq_ignore_ascii_case(&ours))
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
    if enabled {
        return key.set_value(VALUE, &command()?);
    }
    match key.delete_value(VALUE) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
