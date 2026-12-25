//! Safe wrappers over the undocumented Windows audio policy interfaces.
//! Everything here must run on a thread where COM is initialised.

mod app_routing;
pub(super) mod device_id;
mod policy_config;

use app_routing::RoutingFactory;
use windows::Win32::Media::Audio::{EDataFlow, ERole, eCapture, eCommunications, eConsole, eMultimedia, eRender};

use crate::model::Flow;

/// The roles Windows itself sets when a route or default device is changed.
const ROLES: [ERole; 2] = [eConsole, eMultimedia];

pub fn data_flow(flow: Flow) -> EDataFlow {
    match flow {
        Flow::Output => eRender,
        Flow::Input => eCapture,
    }
}

/// Switches the system default device. `communications` also moves the device
/// used for calls.
pub fn set_default_device(device_id: &str, communications: bool) -> windows_core::Result<()> {
    for role in ROLES {
        policy_config::set_default_endpoint(device_id, role)?;
    }
    if communications {
        policy_config::set_default_endpoint(device_id, eCommunications)?;
    }
    Ok(())
}

pub struct AppRouter(RoutingFactory);

impl AppRouter {
    pub fn new() -> windows_core::Result<Self> {
        RoutingFactory::activate().map(Self)
    }

    /// The plain ID of the device `pid` is routed to. `None` = system default.
    pub fn route(&self, pid: u32, flow: Flow) -> windows_core::Result<Option<String>> {
        let id = self.0.get(pid, data_flow(flow), eMultimedia)?;
        Ok(id.map(|id| device_id::unwrap(&id).to_owned()))
    }

    /// Routes `pid` to a device, or back to the system default with `None`.
    pub fn set_route(&self, pid: u32, flow: Flow, device: Option<&str>) -> windows_core::Result<()> {
        let wrapped = device.map(|id| device_id::wrap(id, flow));
        for role in ROLES {
            self.0.set(pid, data_flow(flow), role, wrapped.as_deref())?;
        }
        Ok(())
    }
}
