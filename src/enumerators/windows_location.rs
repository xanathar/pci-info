//! Decoding of the PCI location reported by Windows device properties.
//!
//! Kept free of Windows APIs so it can be unit tested on any host.

use crate::{PciInfoError, PciLocation};

/// Windows packs the PCI segment above the bus number in `SPDRP_BUSNUMBER`.
const BUS_NUMBER_SEGMENT_SHIFT: u32 = 8;
/// `SPDRP_ADDRESS` of a PCI function is `(device << 16) | function`.
const ADDRESS_DEVICE_SHIFT: u32 = 16;

/// Decodes the numeric `SPDRP_BUSNUMBER` and `SPDRP_ADDRESS` properties.
pub(crate) fn decode_pci_location(
    bus_number: u32,
    address: u32,
) -> Result<PciLocation, PciInfoError> {
    let out_of_range = |what: &str| {
        PciInfoError::ParseError(
            format!("{what} out of range: bus number {bus_number:#x}, address {address:#x}").into(),
        )
    };
    let segment = u16::try_from(bus_number >> BUS_NUMBER_SEGMENT_SHIFT)
        .map_err(|_| out_of_range("segment"))?;
    let device =
        u8::try_from(address >> ADDRESS_DEVICE_SHIFT).map_err(|_| out_of_range("device"))?;
    let function = u8::try_from(address & 0xFFFF).map_err(|_| out_of_range("function"))?;

    PciLocation::with_segment(segment, bus_number as u8, device, function)
}

/// Parses `SPDRP_LOCATION_INFORMATION`, either `PCI bus B, device D, function F`
/// or `PCI segment S bus B, device D, function F`.
pub(crate) fn parse_location_information(sloc: &str) -> Result<PciLocation, PciInfoError> {
    let unrecognized =
        || PciInfoError::ParseError(format!("Unrecognized pci location '{sloc}'").into());
    let numbers = sloc
        .split(|c: char| !c.is_ascii_digit())
        .filter(|token| !token.is_empty())
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| unrecognized())?;

    let narrow = |value: u32| u8::try_from(value).map_err(|_| unrecognized());
    let (segment, bus, device, function) = match numbers.as_slice() {
        [bus, device, function] => (0, *bus, *device, *function),
        [segment, bus, device, function] => (*segment, *bus, *device, *function),
        _ => return Err(unrecognized()),
    };

    PciLocation::with_segment(
        u16::try_from(segment).map_err(|_| unrecognized())?,
        narrow(bus)?,
        narrow(device)?,
        narrow(function)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn location(segment: u16, bus: u8, device: u8, function: u8) -> PciLocation {
        PciLocation::with_segment(segment, bus, device, function).unwrap()
    }

    #[test]
    fn decode_pci_location_valid() {
        assert_eq!(
            decode_pci_location(0x003, 0x0000_0000).unwrap(),
            location(0, 3, 0, 0)
        );
        assert_eq!(
            decode_pci_location(0x1FB, 0x0000_0007).unwrap(),
            location(1, 0xfb, 0, 7)
        );
        assert_eq!(
            decode_pci_location(0x100, 0x0002_0001).unwrap(),
            location(1, 0, 2, 1)
        );
        assert_eq!(
            decode_pci_location(0x00FF_FFFF, 0x001F_0007).unwrap(),
            location(0xffff, 0xff, 31, 7)
        );
    }

    #[test]
    fn decode_pci_location_invalid() {
        assert!(decode_pci_location(0x0100_0000, 0).is_err());
        assert!(decode_pci_location(0, 0x0020_0000).is_err());
        assert!(decode_pci_location(0, 0x0000_0008).is_err());
        assert!(decode_pci_location(0, 0x0100_0000).is_err());
    }

    #[test]
    fn parse_location_information_valid() {
        assert_eq!(
            parse_location_information("PCI bus 26, device 31, function 3").unwrap(),
            location(0, 0x1a, 0x1f, 3)
        );
        assert_eq!(
            parse_location_information("PCI segment 0 bus 3, device 0, function 0").unwrap(),
            location(0, 3, 0, 0)
        );
        assert_eq!(
            parse_location_information("PCI segment 1 bus 251, device 0, function 7").unwrap(),
            location(1, 0xfb, 0, 7)
        );
        assert_eq!(
            parse_location_information("PCI segment 1 bus 0, device 2, function 0").unwrap(),
            location(1, 0, 2, 0)
        );
    }

    #[test]
    fn parse_location_information_invalid() {
        assert!(parse_location_information("PCI bus 256, device 0, function 0").is_err());
        assert!(parse_location_information("PCI bus 1, device 0").is_err());
        assert!(parse_location_information("PCI bus 1, device 32, function 0").is_err());
        assert!(parse_location_information("").is_err());
    }
}
