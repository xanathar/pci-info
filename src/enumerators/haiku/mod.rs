use crate::{PciEnumerator, PciInfo, PciInfoError};

#[cfg(target_os = "haiku")]
mod device_manager;

/// A PCI Enumerator for Haiku that walks the kernel device tree through the
/// device manager (the same interface used by the `listdev` command).
///
/// Variants:
/// - `DeviceManager`: only the device manager is used. This reports the PCI
///   ids, location, device class and OS driver but not the revision, the
///   PCI subsystem or the PCI headers.
/// - `Exhaustive`: like `DeviceManager` but in addition reads the PCI
///   configuration space of each device through the `/dev/misc/poke`
///   driver, so that the revision, the PCI subsystem and the PCI headers are
///   also available. If the configuration space of a device cannot be read
///   (for example because `/dev/misc/poke` is not available or not
///   accessible, or because the device is not in PCI domain 0), the affected
///   properties report the error while the rest of the device information
///   is still provided.
///
/// The OS driver is reported as the name of the kernel module that attached
/// to the device (for example `busses/usb/ehci/pci/driver_v1`), or as the
/// name of the legacy driver that claimed the device (for example `hda`).
pub enum HaikuPciEnumerator {
    /// Use only the device manager (no revision, subsystem or PCI headers)
    DeviceManager,
    /// Use the device manager plus `/dev/misc/poke` to read PCI headers
    Exhaustive,
}

impl PciEnumerator for HaikuPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        #[cfg(target_os = "haiku")]
        device_manager::enumerate_pci(matches!(self, HaikuPciEnumerator::Exhaustive))
    }
}

test_enumerator!(
    HaikuPciEnumeratorDeviceManager,
    HaikuPciEnumerator::DeviceManager
);
test_enumerator!(HaikuPciEnumeratorExhaustive, HaikuPciEnumerator::Exhaustive);
