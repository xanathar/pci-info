#[allow(unused_imports)]
use crate::{PciEnumerator, PciInfo, PciInfoError};

#[cfg(any(target_os = "illumos", target_os = "solaris"))]
mod libdevinfo;

/// A PCI Enumerator for illumos that walks a snapshot of the kernel device
/// tree taken with [`libdevinfo`](https://illumos.org/man/3LIB/libdevinfo)
/// and reads the standard PCI properties (`vendor-id`, `device-id`,
/// `class-code`, `reg`, ...) of each device node. It does not require
/// root privileges.
///
/// The PCI segment is always reported as 0.
#[cfg(any(doc, target_os = "illumos"))]
pub struct IllumosDevInfoPciEnumerator;

#[cfg(any(doc, target_os = "illumos"))]
impl PciEnumerator for IllumosDevInfoPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        #[cfg(target_os = "illumos")]
        libdevinfo::enumerate_pci()
    }
}

/// A PCI Enumerator for Oracle Solaris that walks a snapshot of the kernel
/// device tree taken with `libdevinfo` and reads the standard PCI properties
/// (`vendor-id`, `device-id`, `class-code`, `reg`, ...) of each device node.
/// It does not require root privileges.
///
/// illumos and Solaris share the `libdevinfo` interface, and this enumerator
/// shares its implementation with [`IllumosDevInfoPciEnumerator`].
///
/// The PCI segment is always reported as 0.
#[cfg(any(doc, target_os = "solaris"))]
pub struct SolarisDevInfoPciEnumerator;

#[cfg(any(doc, target_os = "solaris"))]
impl PciEnumerator for SolarisDevInfoPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        #[cfg(target_os = "solaris")]
        libdevinfo::enumerate_pci()
    }
}

#[cfg(target_os = "illumos")]
test_enumerator!(IllumosDevInfoPciEnumerator, IllumosDevInfoPciEnumerator);
#[cfg(target_os = "solaris")]
test_enumerator!(SolarisDevInfoPciEnumerator, SolarisDevInfoPciEnumerator);
