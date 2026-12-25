//! `IAudioPolicyConfigFactory`: undocumented, routes one process to one device.
//! It is what Settings > System > Sound > Volume mixer uses.
//!
//! Windows 10 21H2 changed the interface ID but not the layout, so both IDs
//! share one method table. Slots 25 and 26 are the only ones ever called.
//!
//! The real parent is `IInspectable`, which `#[interface]` cannot derive from.
//! Its three methods are spelled out as slots 3 to 5 instead, which gives the
//! same layout.

use std::ffi::c_void;

use windows::Win32::Media::Audio::{EDataFlow, ERole};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows_core::{HRESULT, HSTRING, IUnknown, Interface, interface};

const RUNTIME_CLASS: &str = "Windows.Media.Internal.AudioPolicyConfig";

macro_rules! routing_interface {
    ($name:ident, $iid:literal) => {
        #[interface($iid)]
        unsafe trait $name: IUnknown {
            unsafe fn reserved_03_get_iids(&self) -> HRESULT;
            unsafe fn reserved_04_get_runtime_class_name(&self) -> HRESULT;
            unsafe fn reserved_05_get_trust_level(&self) -> HRESULT;
            unsafe fn reserved_06_add_ctx_volume_change(&self) -> HRESULT;
            unsafe fn reserved_07_remove_ctx_volume_change(&self) -> HRESULT;
            unsafe fn reserved_08_add_ringer_vibrate_state_changed(&self) -> HRESULT;
            unsafe fn reserved_09_remove_ringer_vibrate_state_changed(&self) -> HRESULT;
            unsafe fn reserved_10_set_volume_group_gain_for_id(&self) -> HRESULT;
            unsafe fn reserved_11_get_volume_group_gain_for_id(&self) -> HRESULT;
            unsafe fn reserved_12_get_active_volume_group_for_endpoint(&self) -> HRESULT;
            unsafe fn reserved_13_get_volume_groups_for_endpoint(&self) -> HRESULT;
            unsafe fn reserved_14_get_current_volume_context(&self) -> HRESULT;
            unsafe fn reserved_15_set_volume_group_mute_for_id(&self) -> HRESULT;
            unsafe fn reserved_16_get_volume_group_mute_for_id(&self) -> HRESULT;
            unsafe fn reserved_17_set_ringer_vibrate_state(&self) -> HRESULT;
            unsafe fn reserved_18_get_ringer_vibrate_state(&self) -> HRESULT;
            unsafe fn reserved_19_set_preferred_chat_application(&self) -> HRESULT;
            unsafe fn reserved_20_reset_preferred_chat_application(&self) -> HRESULT;
            unsafe fn reserved_21_get_preferred_chat_application(&self) -> HRESULT;
            unsafe fn reserved_22_get_current_chat_applications(&self) -> HRESULT;
            unsafe fn reserved_23_add_chat_context_changed(&self) -> HRESULT;
            unsafe fn reserved_24_remove_chat_context_changed(&self) -> HRESULT;
            unsafe fn set_persisted_default_audio_endpoint(
                &self,
                process_id: u32,
                flow: EDataFlow,
                role: ERole,
                device_id: *mut c_void,
            ) -> HRESULT;
            unsafe fn get_persisted_default_audio_endpoint(
                &self,
                process_id: u32,
                flow: EDataFlow,
                role: ERole,
                device_id: *mut *mut c_void,
            ) -> HRESULT;
            // Slot 27 clears every app's routing. Left out so it cannot be called.
        }
    };
}

routing_interface!(IRoutingFactory21H2, "ab3d4648-e242-459f-b02f-541c70306324");
routing_interface!(IRoutingFactoryDownlevel, "2a59116d-6c4f-45e0-a74f-707e3fef9258");

enum Factory {
    Current(IRoutingFactory21H2),
    Downlevel(IRoutingFactoryDownlevel),
}

pub struct RoutingFactory(Factory);

impl RoutingFactory {
    /// Fails when this Windows version offers neither known interface.
    pub fn activate() -> windows_core::Result<Self> {
        fn factory<T: Interface>() -> windows_core::Result<T> {
            // SAFETY: COM is initialised on this thread.
            unsafe { RoGetActivationFactory(&HSTRING::from(RUNTIME_CLASS)) }
        }
        factory().map(Factory::Current).or_else(|_| factory().map(Factory::Downlevel)).map(Self)
    }

    /// `None` clears the route, so the process follows the system default.
    /// `wrapped_id` must come from [`super::device_id::wrap`].
    pub fn set(&self, pid: u32, flow: EDataFlow, role: ERole, wrapped_id: Option<&str>) -> windows_core::Result<()> {
        // An empty HSTRING is a null handle, which is how the API spells "none".
        let id = HSTRING::from(wrapped_id.unwrap_or_default());
        // SAFETY: an HSTRING is one pointer. It is borrowed for the call only,
        // and `id` is dropped afterwards.
        unsafe {
            let raw: *mut c_void = std::mem::transmute_copy(&id);
            match &self.0 {
                Factory::Current(f) => f.set_persisted_default_audio_endpoint(pid, flow, role, raw),
                Factory::Downlevel(f) => f.set_persisted_default_audio_endpoint(pid, flow, role, raw),
            }
            .ok()
        }
    }

    /// The wrapped device ID, or `None` when the process follows the default.
    pub fn get(&self, pid: u32, flow: EDataFlow, role: ERole) -> windows_core::Result<Option<String>> {
        let mut id = HSTRING::new();
        // SAFETY: `id` starts as a null handle. The callee stores an owned
        // HSTRING in it, which `id` then frees.
        unsafe {
            let raw = (&raw mut id).cast::<*mut c_void>();
            match &self.0 {
                Factory::Current(f) => f.get_persisted_default_audio_endpoint(pid, flow, role, raw),
                Factory::Downlevel(f) => f.get_persisted_default_audio_endpoint(pid, flow, role, raw),
            }
            .ok()?;
        }
        Ok((!id.is_empty()).then(|| id.to_string_lossy()))
    }
}
