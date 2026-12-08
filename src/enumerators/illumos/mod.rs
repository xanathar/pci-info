use crate::{PciEnumerator, PciInfo, PciInfoError};

#[cfg(target_os = "illumos")]
mod libdevinfo;

/// A PCI Enumerator for illumos that walks a snapshot of the kernel device
/// tree taken with [`libdevinfo`](https://illumos.org/man/3LIB/libdevinfo)
/// and reads the standard PCI properties (`vendor-id`, `device-id`,
/// `class-code`, `reg`, ...) of each device node. It does not require
/// root privileges.
///
/// The PCI segment is always reported as 0.
pub struct IllumosDevInfoPciEnumerator;

impl PciEnumerator for IllumosDevInfoPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        #[cfg(target_os = "illumos")]
        libdevinfo::enumerate_pci()
    }
}

test_enumerator!(IllumosDevInfoPciEnumerator, IllumosDevInfoPciEnumerator);
