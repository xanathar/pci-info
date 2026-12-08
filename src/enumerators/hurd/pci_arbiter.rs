// See:
// - https://www.gnu.org/software/hurd/hurd/translator/pci-arbiter.html
// - pci-arbiter/ in the Hurd sources, for the layout of the exported tree
//
// The arbiter exports one directory level per component of the location,
// with names in fixed-width hex: `dddd/bb/dd/f/config`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::pci_headers::{PciCommonHeader, PciSpecializedHeader};
use crate::{
    PciDevice, PciDeviceEnumerationError, PciDeviceEnumerationErrorImpact, PciInfo, PciInfoError,
    PciLocation,
};

pub(super) fn enumerate_pci(root: PathBuf) -> Result<PciInfo, PciInfoError> {
    let mut pi = PciInfo::empty();

    for (domain, domain_path) in hex_entries(&root, 4)? {
        let domain = domain as u16;

        let buses = match hex_entries(&domain_path, 2) {
            Ok(buses) => buses,
            Err(e) => {
                pi.push_error(PciDeviceEnumerationError::new(
                    PciDeviceEnumerationErrorImpact::Bus,
                    e,
                ));
                continue;
            }
        };

        for (bus, bus_path) in buses {
            if let Err(e) = enumerate_bus(domain, bus as u8, &bus_path, &mut pi) {
                pi.push_error(PciDeviceEnumerationError::new_at_bus(
                    crate::PciBusNumber::with_segment(domain, bus as u8),
                    PciDeviceEnumerationErrorImpact::Bus,
                    e,
                ));
            }
        }
    }

    Ok(pi)
}

fn enumerate_bus(
    domain: u16,
    bus: u8,
    bus_path: &Path,
    pi: &mut PciInfo,
) -> Result<(), PciInfoError> {
    for (dev, dev_path) in hex_entries(bus_path, 2)? {
        for (func, func_path) in hex_entries(&dev_path, 1)? {
            let location = PciLocation::with_segment(domain, bus, dev as u8, func as u8)?;

            match read_device(&func_path.join("config")) {
                Ok(mut device) => {
                    device.properties.location.set_val(location);
                    pi.push_device(device);
                }
                Err(e) => pi.push_error(PciDeviceEnumerationError::new_at_device(
                    location,
                    PciDeviceEnumerationErrorImpact::Device,
                    e,
                )),
            }
        }
    }

    Ok(())
}

fn read_device(config_path: &Path) -> Result<PciDevice, PciInfoError> {
    let config = fs::read(config_path)?;
    let header = PciCommonHeader::with_bytes(&config)?;

    let specialized = match PciSpecializedHeader::length_of_subheader(header.header_type) {
        Some(len) if config.len() >= len => {
            PciSpecializedHeader::read_subheader(header.header_type, &config, true)
        }
        Some(_) => Err(PciInfoError::UnexpectedEof),
        None => Err(PciInfoError::UnknownPciHeaderType(header.header_type)),
    };

    Ok(PciDevice::from_pci_header_result(header, specialized))
}

/// Lists the subdirectories of `path` named as `digits` hex digits, sorted by value
fn hex_entries(path: &Path, digits: usize) -> Result<Vec<(u32, PathBuf)>, PciInfoError> {
    let mut entries = Vec::new();

    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if name.len() != digits || !entry.file_type()?.is_dir() {
            continue;
        }

        let value = u32::from_str_radix(&name, 16).map_err(|_| {
            PciInfoError::ParseError(
                format!("invalid hex name '{name}' in {}", path.display()).into(),
            )
        })?;

        entries.push((value, entry.path()));
    }

    entries.sort_by_key(|(value, _)| *value);
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pci_headers::PciSpecializedHeader;
    use crate::PciDeviceEnumerationErrorLocation;

    fn loc(bus: u8, dev: u8, func: u8) -> PciLocation {
        PciLocation::with_segment(0, bus, dev, func).unwrap()
    }

    // test-data/hurd is a copy of /servers/bus/pci from a QEMU `pc` machine
    // with a PCI-to-PCI bridge and a multi-function device behind it
    #[test]
    fn enumerate_test_data() {
        let pi = enumerate_pci(PathBuf::from("test-data/hurd")).unwrap();

        let found = pi
            .iter()
            .map(|d| {
                let d = d.unwrap();
                (d.location().unwrap(), d.vendor_id(), d.device_id())
            })
            .collect::<Vec<_>>();

        assert_eq!(
            found,
            [
                (loc(0, 0x00, 0), 0x8086, 0x1237),
                (loc(0, 0x01, 0), 0x8086, 0x7000),
                (loc(0, 0x01, 1), 0x8086, 0x7010),
                (loc(0, 0x01, 3), 0x8086, 0x7113),
                (loc(0, 0x02, 0), 0x1234, 0x1111),
                (loc(0, 0x03, 0), 0x8086, 0x100e),
                (loc(0, 0x10, 0), 0x1b36, 0x0001),
                (loc(0, 0x11, 0), 0x1b36, 0x000d),
                (loc(1, 0x01, 0), 0x1af4, 0x1005),
                (loc(1, 0x01, 1), 0x1af4, 0x1002),
            ]
        );

        let bridge = pi
            .iter()
            .flatten()
            .find(|d| d.location().unwrap() == loc(0, 0x10, 0))
            .unwrap();
        match bridge.pci_specialized_header().unwrap() {
            PciSpecializedHeader::PciToPciBridge(b) => assert_eq!(b.secondary_bus_number, 1),
            other => panic!("unexpected header {other:?}"),
        }
    }

    // A device whose configuration space cannot be read (as happens without
    // root privileges) is reported as an error at its location
    #[test]
    fn unreadable_device_reports_location() {
        let root = std::env::temp_dir().join(format!("pci-info-hurd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("0001/02/05/3")).unwrap();
        fs::create_dir_all(root.join("0001/02/06/0")).unwrap();
        fs::write(root.join("0001/02/06/0/config"), [0x86, 0x80]).unwrap();

        let pi = enumerate_pci(root.clone());
        fs::remove_dir_all(&root).unwrap();

        let errors = pi
            .unwrap()
            .iter()
            .map(|r| r.unwrap_err().location())
            .collect::<Vec<_>>();

        let locations = errors
            .into_iter()
            .map(|e| match e {
                PciDeviceEnumerationErrorLocation::Device(l) => l,
                _ => panic!("error is not at a device location"),
            })
            .collect::<Vec<_>>();

        let at = |dev, func| PciLocation::with_segment(1, 2, dev, func).unwrap();
        assert_eq!(locations, [at(5, 3), at(6, 0)]);
    }
}
