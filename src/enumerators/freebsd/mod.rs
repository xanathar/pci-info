#[cfg(any(target_os = "freebsd", target_os = "dragonfly"))]
mod pcidev;

#[allow(unused_imports)]
use crate::{PciEnumerator, PciInfo, PciInfoError};

/// A PCI Enumerator for FreeBSD that uses `ioctl(..., PCIOCGETCONF, ...)`
/// operations over `/dev/pci` to extract partial PCI information
#[cfg(any(doc, target_os = "freebsd"))]
pub struct FreeBsdDevPciEnumerator;

#[cfg(any(doc, target_os = "freebsd"))]
impl PciEnumerator for FreeBsdDevPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        #[cfg(target_os = "freebsd")]
        unsafe {
            pcidev::enumerate_devices()
        }
    }
}

/// A PCI Enumerator for DragonFly BSD that uses `ioctl(..., PCIOCGETCONF, ...)`
/// operations over `/dev/pci` to extract partial PCI information.
///
/// DragonFly BSD inherited the `/dev/pci` interface from FreeBSD, and this
/// enumerator shares its implementation with [`FreeBsdDevPciEnumerator`].
#[cfg(any(doc, target_os = "dragonfly"))]
pub struct DragonFlyBsdDevPciEnumerator;

#[cfg(any(doc, target_os = "dragonfly"))]
impl PciEnumerator for DragonFlyBsdDevPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        #[cfg(target_os = "dragonfly")]
        unsafe {
            pcidev::enumerate_devices()
        }
    }
}

#[cfg(target_os = "freebsd")]
test_enumerator!(FreeBsdDevPciEnumerator, FreeBsdDevPciEnumerator);
#[cfg(target_os = "dragonfly")]
test_enumerator!(DragonFlyBsdDevPciEnumerator, DragonFlyBsdDevPciEnumerator);
