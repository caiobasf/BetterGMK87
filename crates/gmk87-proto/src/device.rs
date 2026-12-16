//! Acesso ao teclado real via HID.

use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use tracing::{debug, info};

use crate::error::{Error, Result};
use crate::packet::Packet;
use crate::transport::Transport;
use crate::via::{ViaPort, VIA_PACKET};

pub const VENDOR_ID: u16 = 0x320F;
/// PID do teclado ligado por cabo.
pub const PRODUCT_ID: u16 = 0x5055;
/// PID do receptor 2.4G. Ele mostra a interface de configuração, mas o firmware do teclado não
/// atende os comandos da tela sem cabo (PROTOCOLO.md §8). Só o firmware do projeto troca a tela por
/// ele ([`crate::project`]).
pub const RECEIVER_PRODUCT_ID: u16 = 0x5088;
/// Última revisão de firmware em que gravar a config de 48 bytes é sabidamente correto. As mais
/// novas (V0111, V0112) têm 64 bytes (`docs/PESQUISA_HARDWARE.md`).
pub const MAX_WRITABLE_REVISION: u16 = 0x0105;
/// Usage page da interface VIA.
const VIA_USAGE_PAGE: u16 = 0xFF60;
/// Usage page da interface de configuração.
pub const CONFIG_USAGE_PAGE: u16 = 0xFF1C;
/// Número da interface USB de configuração (reserva, se o usage page não vier preenchido).
pub const CONFIG_INTERFACE: i32 = 3;

/// Quais interfaces HID listar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFilter {
    /// Qualquer aparelho com VID `0x320F` (inclui um possível receptor 2.4G com outro PID).
    Vendor,
    /// Todos os aparelhos HID do sistema.
    All,
}

/// Uma interface HID (no Windows, cada coleção aparece como uma entrada).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidInterface {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: i32,
    pub usage_page: u16,
    pub usage: u16,
    /// Revisão do firmware (bcdDevice).
    pub revision: u16,
    pub path: String,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
}

impl HidInterface {
    /// É a interface de configuração do GMK87 ligado por cabo?
    pub fn is_config_interface(&self) -> bool {
        self.vendor_id == VENDOR_ID
            && self.product_id == PRODUCT_ID
            && self.usage_page == CONFIG_USAGE_PAGE
    }

    /// É o receptor 2.4G?
    pub fn is_receiver(&self) -> bool {
        self.vendor_id == VENDOR_ID && self.product_id == RECEIVER_PRODUCT_ID
    }

    /// Tem o usage page de configuração, mesmo com outro PID (útil no spike S1).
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
    }
}

/// Lista interfaces HID sem abrir nenhuma.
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

/// Escolhe a interface de configuração: usage page `0xFF1C`; se nenhuma tiver usage page
/// preenchido, a interface número 3. Só considera o PID do cabo.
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

/// Abre a interface de configuração do teclado.
pub fn open_keyboard() -> Result<HidTransport> {
    let api = api()?;
    let list: Vec<HidInterface> = api
        .device_list()
        .filter(|d| d.vendor_id() == VENDOR_ID)
        .map(to_interface)
        .collect();
    debug!(?list, "interfaces do fabricante");

    let chosen = pick_config_interface(&list).ok_or(Error::NotFound)?;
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

/// Abre a interface VIA do teclado ligado por cabo (só para ler, ver [`crate::via`]).
pub fn open_via() -> Result<HidVia> {
    open_via_of(PRODUCT_ID)
}

/// Abre a interface VIA para o firmware do projeto: a do cabo ou a do receptor 2.4G.
pub fn open_project(wireless: bool) -> Result<HidVia> {
    open_via_of(if wireless {
        RECEIVER_PRODUCT_ID
    } else {
        PRODUCT_ID
    })
}

fn open_via_of(product_id: u16) -> Result<HidVia> {
    let api = api()?;
    let chosen = api
        .device_list()
        .map(to_interface)
        .find(|i| {
            i.vendor_id == VENDOR_ID && i.product_id == product_id && i.usage_page == VIA_USAGE_PAGE
        })
        .ok_or(Error::NotFound)?;
    debug!(path = %chosen.path, "abrindo interface VIA");
    Ok(HidVia(open_path(&api, &chosen)?))
}

/// [`ViaPort`] sobre a interface HID real.
pub struct HidVia(HidDevice);

impl ViaPort for HidVia {
    fn write(&mut self, packet: &[u8; VIA_PACKET]) -> Result<()> {
        // O primeiro byte é o report ID; 0 = interface sem report ID.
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

/// [`Transport`] sobre a interface HID real.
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
    fn ignores_other_product_ids() {
        let list = [iface(0x1234, 3, 0xFF1C)];
        assert!(pick_config_interface(&list).is_none());
        assert!(list[0].has_config_usage_page());
    }
}
