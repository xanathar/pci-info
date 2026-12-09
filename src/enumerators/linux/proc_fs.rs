use std::fs;
use std::io::{self, BufRead, Read};
use std::path::PathBuf;

use crate::pci_device::PciDeviceProperties;
use crate::pci_headers::{PciCommonHeader, PciSpecializedHeader};
use crate::pci_info::PciInfo;
use crate::pci_property_result::PropertyResult;
use crate::PciBusNumber;
use crate::{
    PciDevice, PciDeviceEnumerationError, PciDeviceEnumerationErrorImpact, PciInfoError,
    PciLocation,
};

fn read_bus_directory(
    bus_dir: Result<fs::DirEntry, std::io::Error>,
    pi: &mut PciInfo,
    read_extended_headers: bool,
) -> Result<(), PciInfoError> {
    let bus_dir = bus_dir?;

    if !bus_dir.file_type()?.is_dir() {
        return Ok(());
    }

    let bus_num = parse_bus_number(bus_dir.file_name())?;
    let devices_files = fs::read_dir(bus_dir.path())?;

    for device_file in devices_files {
        if let Err(e) = read_pci_header_file(device_file, bus_num, pi, read_extended_headers) {
            pi.push_error(PciDeviceEnumerationError::new_at_bus(
                bus_num,
                PciDeviceEnumerationErrorImpact::Device,
                e,
            ));
        }
    }

    Ok(())
}

fn read_pci_header_file(
    device_file: Result<fs::DirEntry, std::io::Error>,
    bus_num: PciBusNumber,
    pi: &mut PciInfo,
    read_extended_headers: bool,
) -> Result<(), PciInfoError> {
    let device_file = device_file?;

    if !device_file.file_type()?.is_file() {
        return Ok(());
    }

    let (slot, func) = parse_slot_and_func(device_file.file_name())?;

    let location = PciLocation::with_segment(bus_num.segment(), bus_num.bus(), slot, func);

    let mut buffer = [0; PciCommonHeader::MAX_HEADER_LEN];
    let mut f = fs::File::open(device_file.path())?;

    read_loop(&mut f, &mut buffer[0..PciCommonHeader::COMMON_HEADER_LEN])?;

    let header = PciCommonHeader::with_bytes(&buffer)?;

    let mut device = if read_extended_headers {
        let subheader_bytes = PciSpecializedHeader::length_of_subheader(header.header_type);

        let specialized = if let Some(subheader_bytes) = subheader_bytes {
            match read_loop(
                &mut f,
                &mut buffer[PciCommonHeader::COMMON_HEADER_LEN..subheader_bytes],
            ) {
                Ok(()) => PciSpecializedHeader::read_subheader(header.header_type, &buffer, true),
                Err(e) => Err(e),
            }
        } else {
            Err(PciInfoError::UnknownPciHeaderType(header.header_type))
        };

        PciDevice::from_pci_header_result(header, specialized)
    } else {
        PciDevice::from_pci_header_set(header, None)
    };

    device.properties.location.set_res(location);
    pi.push_device(device);

    Ok(())
}

fn read_loop(f: &mut fs::File, buffer: &mut [u8]) -> Result<(), PciInfoError> {
    let mut read_total = 0;

    while read_total < buffer.len() {
        let read_now = f.read(buffer)?;

        if read_now == 0 {
            return Err(PciInfoError::UnexpectedEof);
        }

        read_total += read_now;
    }

    Ok(())
}

fn parse_slot_and_func(filename: std::ffi::OsString) -> Result<(u8, u8), PciInfoError> {
    let Some(slot_func_str) = filename.to_str() else {
        return Err(PciInfoError::ParseError("bus id has invalid code".into()));
    };

    let Some((slot_str, func_str)) = slot_func_str.split_once('.') else {
        return Err(PciInfoError::ParseError(
            format!("slot id is invalid pattern, hh.h expected: '{slot_func_str}'").into(),
        ));
    };

    let slot = u8::from_str_radix(slot_str, 16).map_err(|_| {
        PciInfoError::ParseError(format!("slot id is invalid hex: '{slot_str}'").into())
    })?;

    let func = u8::from_str_radix(func_str, 16).map_err(|_| {
        PciInfoError::ParseError(format!("func id is invalid hex: '{func_str}'").into())
    })?;

    Ok((slot, func))
}

fn mask_format(filename: &[u8]) -> String {
    let mut res = String::with_capacity(filename.len());

    for c in filename.iter() {
        res.push(match c {
            b':' => ':',
            #[cfg(test)]
            b'$' => ':', // we use a placeholder char otherwise Windows cannot checkout the repository
            c if *c >= b'0' && *c <= b'9' => 'h',
            c if *c >= b'a' && *c <= b'f' => 'h',
            c if *c >= b'A' && *c <= b'F' => 'h',
            _ => '?',
        });
    }

    res
}

fn parse_bus_number(filename: std::ffi::OsString) -> Result<PciBusNumber, PciInfoError> {
    let Some(bus_str) = filename.to_str() else {
        return Err(PciInfoError::ParseError("bus id has invalid code".into()));
    };

    let (segment, bus) = match mask_format(bus_str.as_bytes()).as_str() {
        "h" | "hh" => {
            let bus = u8::from_str_radix(bus_str, 16).map_err(|_| {
                PciInfoError::ParseError(format!("bus id is invalid hex: '{bus_str}'").into())
            })?;
            (0, bus)
        }
        "hhhh:hh" => {
            let bus = u8::from_str_radix(&bus_str[5..], 16).map_err(|_| {
                PciInfoError::ParseError(format!("bus id is invalid hex: '{bus_str}'").into())
            })?;
            let seg = u16::from_str_radix(&bus_str[0..4], 16).map_err(|_| {
                PciInfoError::ParseError(format!("segment id is invalid hex: '{bus_str}'").into())
            })?;

            (seg, bus)
        }
        fmt => {
            return Err(PciInfoError::ParseError(
                format!("bus id is invalid format '{fmt}'; value is '{bus_str}'").into(),
            ))
        }
    };

    Ok(PciBusNumber::with_segment(segment, bus))
}

struct DeviceFileEntry {
    location: PciLocation,
    vendor_id: u16,
    device_id: u16,
    irq: Option<u8>,
    kernel_driver: Option<String>,
}

impl DeviceFileEntry {
    fn new(fields: Vec<&str>) -> Result<Self, PciInfoError> {
        if fields.len() < 4 {
            return Err(PciInfoError::ParseError(
                "devices file line has not enough entries".into(),
            ));
        }

        let location =
            PciLocation::with_bdf_u16(u16::from_str_radix(fields[0], 16).map_err(|_| {
                PciInfoError::ParseError(
                    format!("bus id in devices file is invalid hex: '{}'", fields[0]).into(),
                )
            })?);
        let pci_id = u32::from_str_radix(fields[1], 16).map_err(|_| {
            PciInfoError::ParseError(
                format!(
                    "device+vendor id in devices file is invalid hex: '{}'",
                    fields[1]
                )
                .into(),
            )
        })?;
        let vendor_id = (pci_id >> 16) as u16;
        let device_id = (pci_id & 0xFFFF) as u16;
        let irq = u8::from_str_radix(fields[2], 16).ok().filter(|s| *s != 0);
        let kernel_driver = fields
            .get(17)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        Ok(Self {
            location,
            vendor_id,
            device_id,
            irq,
            kernel_driver,
        })
    }
}

fn parse_device_file(
    mut path: PathBuf,
) -> Result<Vec<Result<DeviceFileEntry, PciInfoError>>, PciInfoError> {
    path.push("devices");

    let file = fs::File::open(path)?;
    let lines = io::BufReader::new(file).lines();

    let mut entries = Vec::new();

    for line in lines {
        let line = line?;
        let fields = line.split('\t').map(|s| s.trim()).collect::<Vec<_>>();

        entries.push(DeviceFileEntry::new(fields))
    }

    Ok(entries)
}

fn has_nonzero_segment(bus_directories: &[Result<fs::DirEntry, std::io::Error>]) -> bool {
    bus_directories
        .iter()
        .flatten()
        .filter_map(|d| parse_bus_number(d.file_name()).ok())
        .any(|b| b.segment() != 0)
}

fn parse_sysfs_devices(
    path: PathBuf,
) -> Result<Vec<Result<DeviceFileEntry, PciInfoError>>, PciInfoError> {
    let mut entries = fs::read_dir(path)?
        .map(|d| d.map_err(PciInfoError::from).and_then(parse_sysfs_device))
        .collect::<Vec<_>>();

    // directory order is arbitrary; keep the output stable
    entries.sort_by_key(|e| e.as_ref().ok().map(|e| e.location));

    Ok(entries)
}

fn parse_sysfs_device(device_dir: fs::DirEntry) -> Result<DeviceFileEntry, PciInfoError> {
    let location = parse_sysfs_location(device_dir.file_name())?;
    let dir = device_dir.path();

    let read_hex_u16 = |name: &str| -> Result<u16, PciInfoError> {
        let text = fs::read_to_string(dir.join(name))?;
        let text = text.trim();
        u16::from_str_radix(text.trim_start_matches("0x"), 16).map_err(|_| {
            PciInfoError::ParseError(format!("sysfs {name} is invalid hex: '{text}'").into())
        })
    };

    let vendor_id = read_hex_u16("vendor")?;
    let device_id = read_hex_u16("device")?;

    // same semantics as the `devices` file: 0 or values not fitting a u8 mean no IRQ
    let irq = fs::read_to_string(dir.join("irq"))
        .ok()
        .and_then(|s| s.trim().parse::<u8>().ok())
        .filter(|irq| *irq != 0);

    let kernel_driver = fs::read_link(dir.join("driver"))
        .ok()
        .and_then(|l| l.file_name().map(|n| n.to_string_lossy().into_owned()));

    Ok(DeviceFileEntry {
        location,
        vendor_id,
        device_id,
        irq,
        kernel_driver,
    })
}

/// Parses a sysfs device directory name, in the `ssss:bb:dd.f` format
fn parse_sysfs_location(filename: std::ffi::OsString) -> Result<PciLocation, PciInfoError> {
    let Some(name) = filename.to_str() else {
        return Err(PciInfoError::ParseError(
            "device id has invalid code".into(),
        ));
    };

    if mask_format(name.as_bytes()) != "hhhh:hh:hh?h" || name.as_bytes()[10] != b'.' {
        return Err(PciInfoError::ParseError(
            format!("sysfs device id is invalid format: '{name}'").into(),
        ));
    }

    let bus_num = parse_bus_number(name[0..7].into())?;
    let (slot, func) = parse_slot_and_func(name[8..].into())?;

    PciLocation::with_segment(bus_num.segment(), bus_num.bus(), slot, func)
}

pub(super) fn enumerate_pci(
    mut path: PathBuf,
    sysfs_path: Option<PathBuf>,
    read_headers: bool,
    read_extended_headers: bool,
    read_device_file: bool,
) -> Result<PciInfo, PciInfoError> {
    path.push("pci");

    let mut pi = PciInfo::empty();
    let bus_directories = fs::read_dir(&path)?.collect::<Vec<_>>();

    let dev_file_entries = if !read_device_file {
        Ok(Vec::new())
    } else if has_nonzero_segment(&bus_directories) {
        // The `devices` file encodes only bus, device and function: with devices
        // outside of segment 0 the locations it reports would be ambiguous, so
        // the same data is read from sysfs instead.
        match sysfs_path {
            Some(sysfs_path) => parse_sysfs_devices(sysfs_path),
            None => Err(PciInfoError::ValueNotFound(Some(
                "sysfs directory, needed to read OS data of devices outside PCI segment 0".into(),
            ))),
        }
    } else {
        parse_device_file(path)
    };

    if read_headers {
        for bus_dir in bus_directories.into_iter() {
            if let Err(e) = read_bus_directory(bus_dir, &mut pi, read_extended_headers) {
                pi.push_error(PciDeviceEnumerationError::new(
                    PciDeviceEnumerationErrorImpact::Bus,
                    e,
                ));
            }
        }

        // if we *also* read the device file, let's merge the info by bus-id
        if read_device_file {
            match dev_file_entries {
                Ok(mut dev_file_entries) => {
                    for entry in dev_file_entries.drain(..) {
                        match entry {
                            Ok(mut entry) => {
                                if let Some(dev) = pi.find_device_mut(entry.location) {
                                    dev.properties.os_driver.set_val(entry.kernel_driver.take());
                                    dev.properties.os_irq.set_val(entry.irq);
                                }
                            }
                            Err(e) => pi.push_error(PciDeviceEnumerationError::new(
                                PciDeviceEnumerationErrorImpact::DeviceProperties,
                                e,
                            )),
                        }
                    }
                }
                Err(e) => pi.mutate_devices(|dev| {
                    dev.properties.os_driver.set_err(e.clone());
                    dev.properties.os_irq.set_err(e.clone());
                }),
            }
        }
    } else if read_device_file {
        let mut dev_file_entries = dev_file_entries?;

        for entry in dev_file_entries.drain(..) {
            match entry {
                Ok(d) => {
                    pi.push_device(PciDevice::new(
                        d.vendor_id,
                        d.device_id,
                        PciDeviceProperties {
                            location: PropertyResult::with_val(d.location),
                            os_irq: PropertyResult::with_val(d.irq),
                            os_driver: PropertyResult::with_val(d.kernel_driver),
                            ..Default::default()
                        },
                    ));
                }
                Err(e) => {
                    pi.push_error(PciDeviceEnumerationError::new(
                        PciDeviceEnumerationErrorImpact::Device,
                        e,
                    ));
                }
            }
        }
    } else {
        unreachable!(); // just in case
    }

    Ok(pi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sysfs_location_parsing() {
        let loc = parse_sysfs_location("1234:0a:1f.7".into()).unwrap();
        assert_eq!(
            loc,
            PciLocation::with_segment(0x1234, 0x0a, 0x1f, 7).unwrap()
        );

        // placeholder used in test data paths, see `mask_format`
        let loc = parse_sysfs_location("0001$00$00.0".into()).unwrap();
        assert_eq!(loc, PciLocation::with_segment(1, 0, 0, 0).unwrap());

        for bad in [
            "0000:00:00",
            "00:00.0",
            "0000:00:00:0",
            "0000:00:20.0",
            "000g:00:00.0",
        ] {
            assert!(parse_sysfs_location(bad.into()).is_err(), "{bad}");
        }
    }

    // test-data/linux/s390x has devices in segments 0001, 0005 and 1234, all at 00:00.0
    #[test]
    fn multiple_segments_without_sysfs() {
        let path = PathBuf::from("test-data/linux/s390x");

        let pi = enumerate_pci(path.clone(), None, true, true, true).unwrap();
        let mut found = pi
            .iter()
            .map(|d| {
                let d = d.unwrap();
                assert!(d.os_driver().is_err());
                assert!(d.os_irq().is_err());
                (d.location().unwrap(), d.vendor_id(), d.device_id())
            })
            .collect::<Vec<_>>();
        found.sort();

        let loc = |seg| PciLocation::with_segment(seg, 0, 0, 0).unwrap();
        assert_eq!(
            found,
            [
                (loc(0x0001), 0x1af4, 0x1041),
                (loc(0x0005), 0x1af4, 0x1044),
                (loc(0x1234), 0x8086, 0x10d3),
            ]
        );

        // the devices file alone cannot tell the segments apart
        assert!(enumerate_pci(path, None, false, false, true).is_err());
    }
}
