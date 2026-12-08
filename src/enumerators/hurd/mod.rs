#[allow(unused_imports)]
use crate::{PciEnumerator, PciInfo, PciInfoError};

mod pci_arbiter;

/// A PCI Enumerator for GNU/Hurd that reads the PCI configuration space of
/// each device from the filesystem exported by the `pci-arbiter` translator
/// (`/servers/bus/pci/<domain>/<bus>/<device>/<function>/config`).
///
/// By default the arbiter only lets root read the configuration space:
/// without root privileges every device is reported as an error carrying
/// its PCI location.
#[cfg(any(doc, target_os = "hurd"))]
pub struct HurdPciArbiterPciEnumerator;

#[cfg(any(doc, target_os = "hurd"))]
impl PciEnumerator for HurdPciArbiterPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        pci_arbiter::enumerate_pci(std::path::PathBuf::from("/servers/bus/pci"))
    }
}

#[cfg(target_os = "hurd")]
test_enumerator!(HurdPciArbiterPciEnumerator, HurdPciArbiterPciEnumerator);
