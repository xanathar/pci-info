//! This module implements the various enumerations that can be used to enumerate
//! PCI devices. In addition, it also provides the `default_pci_enumerator()`
//! function to create the current platform's default enumerator.
//!
//! # Currently implemented enumerators
//!
//! Enumerator                                     | Platforms | PCI id | PCI location | Revision | Device class | PCI subsystem | Assigned IRQ | OS driver
//! ---------------------------------------------- | --------- | ------ | ------------ | -------- | ------------ | ----------------- | ------------ | ----------
//! [`DragonFlyBsdDevPciEnumerator`]                   | DragonFly BSD | ✅ | ✅       | ✅ | ✅ | ✅ | ❌ | ✅
//! [`FreeBsdDevPciEnumerator`]                        | FreeBSD | ✅ | ✅             | ✅ | ✅ | ✅ | ❌ | ✅
//! [`HaikuPciEnumerator::DeviceManager`]             | Haiku   | ✅ | ✅             | ❌ | ✅ | ❌ | ❌ | ✅
//! [`HaikuPciEnumerator::Exhaustive`]<sup>6</sup>     | Haiku   | ✅ | ✅             | ✅ | ✅ | ✅ | ❌ | ✅
//! [`HurdPciArbiterPciEnumerator`]<sup>7</sup>      | GNU/Hurd | ✅ | ✅            | ✅ | ✅ | ✅ | ❌ | ❌
//! [`IllumosDevInfoPciEnumerator`]                   | illumos | ✅ | ✅<sup>2</sup> | ✅ | ✅ | ✅ | ❌ | ✅
//! [`LinuxProcFsPciEnumerator::Fastest`]<sup>5</sup>              | Linux   | ✅ | ✅<sup>2</sup> | ❌ | ❌ | ❌ | ✅ | ✅
//! [`LinuxProcFsPciEnumerator::HeadersOnly`]<sup>5</sup>          | Linux   | ✅ | ✅<sup>2</sup> | ✅ | ✅ | ✅ | ❌ | ❌
//! [`LinuxProcFsPciEnumerator::SkipNoncommonHeaders`]<sup>5</sup> | Linux   | ✅ | ✅<sup>2</sup> | ✅ | ✅ | ❌ | ✅ | ✅
//! [`LinuxProcFsPciEnumerator::Exhaustive`]<sup>5</sup>           | Linux   | ✅ | ✅<sup>2</sup> | ✅ | ✅ | ✅ | ✅ | ✅
//! [`SolarisDevInfoPciEnumerator`]                   | Solaris | ✅ | ✅<sup>2</sup> | ✅ | ✅ | ✅ | ❌ | ✅
//! [`MacOsIoKitPciEnumerator`]<sup>3</sup>            | macOS   | ✅ | ⚠️<sup>1, 2</sup> | ✅ | ✅ | ✅ | ❌ | ❌
//! [`WindowsSetupApiPciEnumerator`]                   | Windows | ✅ | ⚠️<sup>1, 2</sup> | ✅ | ✅ | ✅ | ❌ | ❌
//! [`WindowsWmiPciEnumerator`]<sup>4</sup>            | Windows | ✅ | ❌ | ✅ | ✅ | ✅ | ❌ | ❌
//!
//! Notes:
//! - (1) = The PCI location on this enumerator is parsed from human readable strings; that parsing might fail or the information might be incorrect.
//! - (2) = The PCI location on this enumerator might not support multiple PCI segments/domains correctly.
//! - (3) = Apparently most of the devices in Apple silicon Macs are not PCI/PCIe. As such PCI enumeration on Apple silicon computers return quite a short list.
//! - (4) = Usage of the `WindowsWmiPciEnumerator` requires enabling the optional `enum_win32_wmi` feature.
//! - (5) = This enumerator can also run on a copy of the `proc` file system to perform offline enumeration for tests or forensics.
//! - (6) = Revision, PCI subsystem and PCI headers are read through the `/dev/misc/poke` driver, and only for devices in PCI domain 0.
//! - (7) = By default only root can read the PCI configuration space on GNU/Hurd; for other users every device is reported as an error carrying its PCI location.

use crate::{pci_info::PciInfo, PciInfoError};

#[cfg(any(doc, target_os = "windows"))]
mod windows;
#[cfg(any(doc, target_os = "windows"))]
pub use windows::*;

#[cfg(any(doc, target_os = "macos"))]
mod macos;
#[cfg(any(doc, target_os = "macos"))]
pub use macos::*;

#[cfg(any(doc, target_os = "linux"))]
mod linux;
#[cfg(any(doc, target_os = "linux"))]
pub use linux::*;

#[cfg(any(doc, target_os = "freebsd", target_os = "dragonfly"))]
mod freebsd;
#[cfg(any(doc, target_os = "freebsd", target_os = "dragonfly"))]
pub use freebsd::*;

#[cfg(any(doc, target_os = "illumos", target_os = "solaris"))]
mod illumos;
#[cfg(any(doc, target_os = "illumos", target_os = "solaris"))]
pub use illumos::*;

#[cfg(any(doc, test, target_os = "hurd"))]
mod hurd;
#[cfg(any(doc, target_os = "hurd"))]
pub use hurd::*;

#[cfg(any(doc, target_os = "haiku"))]
mod haiku;
#[cfg(any(doc, target_os = "haiku"))]
pub use haiku::*;

/// A trait that is implemented by all types able to enumerate PCI
/// devices.
pub trait PciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError>;
}

/// Creates the default PCI enumerator for the platform in use. If
/// no default PCI enumerator is available for the platform, it
/// returns `PciInfoError::NoDefaultPciEnumeratorForPlatform`.
pub fn default_pci_enumerator() -> Result<impl PciEnumerator, PciInfoError> {
    #[cfg(target_os = "windows")]
    return Ok(WindowsSetupApiPciEnumerator);

    #[cfg(target_os = "macos")]
    return Ok(MacOsIoKitPciEnumerator);

    #[cfg(target_os = "freebsd")]
    return Ok(FreeBsdDevPciEnumerator);

    #[cfg(target_os = "dragonfly")]
    return Ok(DragonFlyBsdDevPciEnumerator);

    #[cfg(target_os = "linux")]
    return Ok(LinuxProcFsPciEnumerator::Exhaustive);

    #[cfg(target_os = "illumos")]
    return Ok(IllumosDevInfoPciEnumerator);

    #[cfg(target_os = "solaris")]
    return Ok(SolarisDevInfoPciEnumerator);

    #[cfg(target_os = "haiku")]
    return Ok(HaikuPciEnumerator::Exhaustive);

    #[cfg(target_os = "hurd")]
    return Ok(HurdPciArbiterPciEnumerator);

    #[cfg(not(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "illumos",
        target_os = "solaris",
        target_os = "haiku",
        target_os = "hurd"
    )))]
    Err::<InvalidPciEnumerator, PciInfoError>(PciInfoError::NoDefaultPciEnumeratorForPlatform)
}

#[allow(dead_code)]
struct InvalidPciEnumerator;
impl PciEnumerator for InvalidPciEnumerator {
    fn enumerate_pci(self) -> Result<PciInfo, PciInfoError> {
        unreachable!()
    }
}
