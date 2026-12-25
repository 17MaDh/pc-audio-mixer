//! `IPolicyConfig`: undocumented, switches the system default device.
//!
//! Only slot 13 is ever called. The placeholders exist to keep it in slot 13.

use windows::Win32::Media::Audio::ERole;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, PCWSTR, interface};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    unsafe fn reserved_03_get_mix_format(&self) -> HRESULT;
    unsafe fn reserved_04_get_device_format(&self) -> HRESULT;
    unsafe fn reserved_05_reset_device_format(&self) -> HRESULT;
    unsafe fn reserved_06_set_device_format(&self) -> HRESULT;
    unsafe fn reserved_07_get_processing_period(&self) -> HRESULT;
    unsafe fn reserved_08_set_processing_period(&self) -> HRESULT;
    unsafe fn reserved_09_get_share_mode(&self) -> HRESULT;
    unsafe fn reserved_10_set_share_mode(&self) -> HRESULT;
    unsafe fn reserved_11_get_property_value(&self) -> HRESULT;
    unsafe fn reserved_12_set_property_value(&self) -> HRESULT;
    unsafe fn set_default_endpoint(&self, device_id: PCWSTR, role: ERole) -> HRESULT;
}

/// Makes `device_id` (a plain MMDevice ID) the default for `role`.
/// The device's own direction decides whether that is output or input.
pub fn set_default_endpoint(device_id: &str, role: ERole) -> windows_core::Result<()> {
    let id = HSTRING::from(device_id);
    // SAFETY: COM is initialised on this thread, the IID was accepted by the
    // class, and `id` outlives the call.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        policy.set_default_endpoint(PCWSTR(id.as_ptr()), role).ok()
    }
}
