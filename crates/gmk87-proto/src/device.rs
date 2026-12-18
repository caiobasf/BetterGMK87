//! Access to the real keyboard via HID.

use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use tracing::{debug, info};

use crate::error::{Error, Result};
use crate::packet::Packet;
use crate::transport::Transport;
use crate::via::{ViaPort, VIA_PACKET};

pub const VENDOR_ID: u16 = 0x320F;
/// PID of the keyboard connected by cable.
pub const PRODUCT_ID: u16 = 0x5055;
/// PID of the 2.4G receiver. It exposes the config interface, but the keyboard firmware does not
/// answer the screen commands without a cable (PROTOCOLO.md §8). Only the project firmware
/// switches the screen through it ([`crate::project`]).
pub const RECEIVER_PRODUCT_ID: u16 = 0x5088;
/// Last firmware revision on which writing the 48-byte config is known to be correct. Newer
/// ones (V0111, V0112) have 64 bytes (`docs/PESQUISA_HARDWARE.md`).
pub const MAX_WRITABLE_REVISION: u16 = 0x0105;
/// Usage page of the VIA interface.
const VIA_USAGE_PAGE: u16 = 0xFF60;
/// Usage page of the config interface.
pub const CONFIG_USAGE_PAGE: u16 = 0xFF1C;
/// USB interface number of the config interface (fallback, if the usage page is not filled in).
pub const CONFIG_INTERFACE: i32 = 3;

/// Which HID interfaces to list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFilter {
    /// Any device with VID `0x320F` (includes a possible 2.4G receiver with another PID).
    Vendor,
    /// Every HID device on the system.
    All,
}

/// One HID interface (on Windows, each collection shows up as an entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidInterface {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: i32,
    pub usage_page: u16,
    pub usage: u16,
    /// Firmware revision (bcdDevice).
    pub revision: u16,
    pub path: String,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    /// Serial number the device reports (many report none).
    pub serial: Option<String>,
    /// Connected over Bluetooth (rather than USB, cable or receiver).
    pub bluetooth: bool,
}

impl HidInterface {
    /// Is this the config interface of the GMK87 connected by cable?
    pub fn is_config_interface(&self) -> bool {
        self.vendor_id == VENDOR_ID
            && self.product_id == PRODUCT_ID
            && self.usage_page == CONFIG_USAGE_PAGE
    }

    /// Is this the 2.4G receiver?
    pub fn is_receiver(&self) -> bool {
        self.vendor_id == VENDOR_ID && self.product_id == RECEIVER_PRODUCT_ID
    }

    /// Has the config usage page, even with another PID (useful in spike S1).
    pub fn has_config_usage_page(&self) -> bool {
        self.vendor_id == VENDOR_ID && self.usage_page == CONFIG_USAGE_PAGE
    }
}

fn api() -> Result<HidApi> {
    HidApi::new().map_err(Error::from)
}

fn to_interface(d: &hidapi::DeviceInfo) -> HidInterface {
    HidInterface {
        vendor_id: d.vendor_id(),
        product_id: d.product_id(),
        interface_number: d.interface_number(),
        usage_page: d.usage_page(),
        usage: d.usage(),
        revision: d.release_number(),
        path: d.path().to_string_lossy().into_owned(),
        manufacturer: d.manufacturer_string().map(str::to_owned),
        product: d.product_string().map(str::to_owned),
        serial: d
            .serial_number()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        bluetooth: matches!(d.bus_type(), hidapi::BusType::Bluetooth),
    }
}

/// Lists HID interfaces without opening any.
pub fn list_interfaces(filter: ListFilter) -> Result<Vec<HidInterface>> {
    let api = api()?;
    let mut out: Vec<HidInterface> = api
        .device_list()
        .filter(|d| filter == ListFilter::All || d.vendor_id() == VENDOR_ID)
        .map(to_interface)
        .collect();
    out.sort_by(|a, b| {
        (
            a.vendor_id,
            a.product_id,
            a.interface_number,
            a.usage_page,
            &a.path,
        )
            .cmp(&(
                b.vendor_id,
                b.product_id,
                b.interface_number,
                b.usage_page,
                &b.path,
            ))
    });
    Ok(out)
}

/// Device chosen by the user when the keyboard is not recognized automatically (another PID,
/// another board revision). With it, only the interfaces of that VID/PID are considered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceId {
    pub vendor_id: u16,
    pub product_id: u16,
}

impl DeviceId {
    pub fn matches(&self, i: &HidInterface) -> bool {
        i.vendor_id == self.vendor_id && i.product_id == self.product_id
    }
}

impl HidInterface {
    /// VIA interface (`0xFF60`), which the project firmware talks over.
    pub fn is_via(&self) -> bool {
        self.usage_page == VIA_USAGE_PAGE
    }
}

/// A device (VID/PID) and a summary of its interfaces, for the user to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSummary {
    pub id: DeviceId,
    pub name: String,
    /// Has the VIA interface (`0xFF60`).
    pub via: bool,
    /// Has the screen config interface (`0xFF1C`, or no. 3 without a usage page).
    pub config: bool,
    pub revision: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
}

impl DeviceSummary {
    /// May be a GMK87: from the manufacturer, or with one of the interfaces the app uses.
    pub fn is_candidate(&self) -> bool {
        self.id.vendor_id == VENDOR_ID || self.via || self.config
    }
}

/// Groups interfaces by device, candidates first.
pub fn summarize(list: &[HidInterface]) -> Vec<DeviceSummary> {
    let mut out: Vec<DeviceSummary> = Vec::new();
    for i in list {
        let id = DeviceId {
            vendor_id: i.vendor_id,
            product_id: i.product_id,
        };
        let index = match out.iter().position(|d| d.id == id) {
            Some(n) => n,
            None => {
                let name = [&i.manufacturer, &i.product]
                    .into_iter()
                    .flatten()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push(DeviceSummary {
                    id,
                    name: if name.is_empty() {
                        "Aparelho HID sem nome".into()
                    } else {
                        name
                    },
                    via: false,
                    config: false,
                    revision: i.revision,
                    manufacturer: i.manufacturer.clone(),
                    product: i.product.clone(),
                    serial: None,
                });
                out.len() - 1
            }
        };
        let d = &mut out[index];
        if d.serial.is_none() {
            d.serial.clone_from(&i.serial);
        }
        d.via |= i.is_via();
        d.config |= i.usage_page == CONFIG_USAGE_PAGE
            || (i.usage_page == 0 && i.interface_number == CONFIG_INTERFACE);
    }
    out.sort_by_key(|d| {
        (
            !d.is_candidate(),
            d.id.vendor_id != VENDOR_ID,
            d.name.to_lowercase(),
        )
    });
    out
}

/// Picks the config interface: usage page `0xFF1C`; if none has a usage page filled in,
/// interface number 3. Only considers the cable PID.
fn pick_config_interface(list: &[HidInterface]) -> Option<&HidInterface> {
    list.iter().find(|i| i.is_config_interface()).or_else(|| {
        list.iter().find(|i| {
            i.vendor_id == VENDOR_ID
                && i.product_id == PRODUCT_ID
                && i.usage_page == 0
                && i.interface_number == CONFIG_INTERFACE
        })
    })
}

/// Config interface of a chosen device: `0xFF1C`, or no. 3 without a usage page.
fn pick_config_of(list: &[HidInterface], id: DeviceId) -> Option<&HidInterface> {
    let mine = || list.iter().filter(move |i| id.matches(i));
    mine()
        .find(|i| i.usage_page == CONFIG_USAGE_PAGE)
        .or_else(|| mine().find(|i| i.usage_page == 0 && i.interface_number == CONFIG_INTERFACE))
}

/// Opens the keyboard's config interface.
pub fn open_keyboard() -> Result<HidTransport> {
    open_keyboard_on(None)
}

/// Like [`open_keyboard`], but on the device chosen by the user, if any.
pub fn open_keyboard_on(device: Option<DeviceId>) -> Result<HidTransport> {
    let api = api()?;
    let list: Vec<HidInterface> = api
        .device_list()
        .filter(|d| match device {
            Some(id) => d.vendor_id() == id.vendor_id && d.product_id() == id.product_id,
            None => d.vendor_id() == VENDOR_ID,
        })
        .map(to_interface)
        .collect();
    debug!(?list, "interfaces do aparelho");

    let chosen = match device {
        Some(id) => pick_config_of(&list, id),
        None => pick_config_interface(&list),
    }
    .ok_or(Error::NotFound)?;
    info!(path = %chosen.path, "abrindo interface de configuração");
    Ok(HidTransport {
        device: open_path(&api, chosen)?,
        interface: chosen.clone(),
    })
}

fn open_path(api: &HidApi, interface: &HidInterface) -> Result<HidDevice> {
    let path = std::ffi::CString::new(interface.path.clone())
        .map_err(|_| Error::Hid("caminho HID inválido".into()))?;
    Ok(api.open_path(&path)?)
}

/// Opens the VIA interface of the keyboard connected by cable (read-only, see [`crate::via`]).
pub fn open_via() -> Result<HidVia> {
    open_project(false)
}

/// Opens the VIA interface for the project firmware: the cable's or the 2.4G receiver's.
pub fn open_project(wireless: bool) -> Result<HidVia> {
    open_project_on(wireless, None)
}

/// Like [`open_project`]; with a chosen device, opens that device's VIA interface.
pub fn open_project_on(wireless: bool, device: Option<DeviceId>) -> Result<HidVia> {
    open_via_of(device.unwrap_or(DeviceId {
        vendor_id: VENDOR_ID,
        product_id: if wireless {
            RECEIVER_PRODUCT_ID
        } else {
            PRODUCT_ID
        },
    }))
}

fn open_via_of(id: DeviceId) -> Result<HidVia> {
    let api = api()?;
    let chosen = api
        .device_list()
        .map(to_interface)
        .find(|i| id.matches(i) && i.is_via())
        .ok_or(Error::NotFound)?;
    debug!(path = %chosen.path, "abrindo interface VIA");
    Ok(HidVia(open_path(&api, &chosen)?))
}

/// [`ViaPort`] over the real HID interface.
pub struct HidVia(HidDevice);

impl ViaPort for HidVia {
    fn write(&mut self, packet: &[u8; VIA_PACKET]) -> Result<()> {
        // The first byte is the report ID; 0 = interface without a report ID.
        let mut report = [0u8; VIA_PACKET + 1];
        report[1..].copy_from_slice(packet);
        self.0.write(&report)?;
        Ok(())
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        read_report(&self.0, timeout)
    }
}

fn read_report(device: &HidDevice, timeout: Duration) -> Result<Option<Vec<u8>>> {
    let mut buf = [0u8; 64];
    let ms = i32::try_from(timeout.as_millis())
        .unwrap_or(i32::MAX)
        .max(1);
    let n = device.read_timeout(&mut buf, ms)?;
    Ok((n > 0).then(|| buf[..n].to_vec()))
}

/// [`Transport`] over the real HID interface.
pub struct HidTransport {
    device: HidDevice,
    interface: HidInterface,
}

impl HidTransport {
    pub fn interface(&self) -> &HidInterface {
        &self.interface
    }
}

impl Transport for HidTransport {
    fn write(&mut self, packet: &Packet) -> Result<()> {
        let written = self.device.write(packet)?;
        if written < packet.len() {
            return Err(Error::Hid(format!(
                "escrita incompleta: {written} de {} bytes",
                packet.len()
            )));
        }
        Ok(())
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        read_report(&self.device, timeout)
    }

    fn firmware_revision(&self) -> Option<u16> {
        Some(self.interface.revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(pid: u16, n: i32, page: u16) -> HidInterface {
        HidInterface {
            vendor_id: VENDOR_ID,
            product_id: pid,
            interface_number: n,
            usage_page: page,
            usage: 0,
            revision: 0x0105,
            path: format!("pid{pid:04x}-mi{n}-up{page:04x}"),
            manufacturer: None,
            product: None,
            serial: None,
            bluetooth: false,
        }
    }

    #[test]
    fn picks_vendor_usage_page() {
        let list = [
            iface(PRODUCT_ID, 0, 0x0001),
            iface(PRODUCT_ID, 1, 0xFF60),
            iface(PRODUCT_ID, 3, 0xFF1C),
        ];
        assert_eq!(pick_config_interface(&list).unwrap().usage_page, 0xFF1C);
    }

    #[test]
    fn falls_back_to_interface_3_without_usage_page() {
        let list = [iface(PRODUCT_ID, 1, 0), iface(PRODUCT_ID, 3, 0)];
        assert_eq!(pick_config_interface(&list).unwrap().interface_number, 3);
    }

    #[test]
    fn chosen_device_uses_its_own_interfaces() {
        let mut other = iface(0x1234, 3, 0);
        other.vendor_id = 0x0C45;
        let list = [iface(PRODUCT_ID, 3, 0xFF1C), other.clone()];
        let id = DeviceId {
            vendor_id: 0x0C45,
            product_id: 0x1234,
        };
        assert_eq!(pick_config_of(&list, id), Some(&other));
        let summary = summarize(&list);
        assert_eq!(summary[0].id.vendor_id, VENDOR_ID);
        assert!(summary[1].config && !summary[1].via);
    }

    #[test]
    fn ignores_other_product_ids() {
        let list = [iface(0x1234, 3, 0xFF1C)];
        assert!(pick_config_interface(&list).is_none());
        assert!(list[0].has_config_usage_page());
    }
}
