//! Coarse network connectivity state, queried from NetworkManager.
//!
//! Only the current connection kind is exposed; this is meant for status
//! indicators, not for configuring or scanning networks.

use zbus::blocking::Connection;
use zbus::proxy;
use zbus::zvariant::OwnedObjectPath;

/// How the machine is currently connected to the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkState {
    Wifi,
    Wired,
    Offline,
    Unknown,
}

const NM_DEVICE_TYPE_ETHERNET: u32 = 1;
const NM_DEVICE_TYPE_WIFI: u32 = 2;
const NM_DEVICE_STATE_ACTIVATED: u32 = 100;

#[proxy(
    interface = "org.freedesktop.NetworkManager",
    default_service = "org.freedesktop.NetworkManager",
    default_path = "/org/freedesktop/NetworkManager"
)]
trait Manager {
    #[zbus(property)]
    fn devices(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
}

#[proxy(
    interface = "org.freedesktop.NetworkManager.Device",
    default_service = "org.freedesktop.NetworkManager"
)]
trait Device {
    #[zbus(property, name = "DeviceType")]
    fn device_type(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn state(&self) -> zbus::Result<u32>;
}

/// Current connectivity: Wi‑Fi or wired if a device is activated, otherwise
/// offline.  `Unknown` means NetworkManager could not be queried at all.
pub fn state() -> NetworkState {
    let Ok(connection) = Connection::system() else {
        return NetworkState::Unknown;
    };
    let Ok(manager) = ManagerProxyBlocking::new(&connection) else {
        return NetworkState::Unknown;
    };
    let Ok(devices) = manager.devices() else {
        return NetworkState::Unknown;
    };

    let mut wired = false;
    for path in devices {
        let Some(proxy) = DeviceProxyBlocking::builder(&connection)
            .path(path)
            .ok()
            .and_then(|builder| builder.build().ok())
        else {
            continue;
        };
        let Ok(kind) = proxy.device_type() else {
            continue;
        };
        let Ok(device_state) = proxy.state() else {
            continue;
        };
        if device_state != NM_DEVICE_STATE_ACTIVATED {
            continue;
        }
        match kind {
            NM_DEVICE_TYPE_WIFI => return NetworkState::Wifi,
            NM_DEVICE_TYPE_ETHERNET => wired = true,
            _ => {}
        }
    }

    if wired {
        NetworkState::Wired
    } else {
        NetworkState::Offline
    }
}
