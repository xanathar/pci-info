// See:
// - https://illumos.org/man/3LIB/libdevinfo
// - https://illumos.org/man/3DEVINFO/di_init
// - https://illumos.org/man/3DEVINFO/di_prop_lookup_bytes
// - IEEE 1275 PCI bus binding, for the meaning of the `reg` property
//
// Oracle Solaris 11.4 declares the same constants and functions, in
// <libdevinfo.h>, <sys/devinfo_impl.h> and <sys/ddipropdefs.h>.

use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr};
use std::io;

use crate::{
    pci_device::PciDeviceProperties, pci_property_result::PropertyResult, PciDevice,
    PciDeviceEnumerationError, PciDeviceEnumerationErrorImpact, PciInfo, PciInfoError, PciLocation,
};

type DiNode = *mut c_void;
type DevT = c_ulong;

const DIIOC: c_uint = 0xdf << 8;
const DINFOSUBTREE: c_uint = DIIOC | 0x01;
const DINFOPROP: c_uint = DIIOC | 0x04;

const DDI_DEV_T_ANY: DevT = -2i64 as DevT;

#[link(name = "devinfo")]
extern "C" {
    fn di_init(phys_path: *const c_char, flag: c_uint) -> DiNode;
    fn di_fini(root: DiNode);
    fn di_child_node(node: DiNode) -> DiNode;
    fn di_sibling_node(node: DiNode) -> DiNode;
    fn di_driver_name(node: DiNode) -> *const c_char;
    fn di_prop_lookup_ints(
        dev: DevT,
        node: DiNode,
        prop_name: *const c_char,
        prop_data: *mut *const c_int,
    ) -> c_int;
}

/// Owns a device tree snapshot and releases it on drop
struct Snapshot(DiNode);

impl Drop for Snapshot {
    fn drop(&mut self) {
        unsafe { di_fini(self.0) }
    }
}

pub(super) fn enumerate_pci() -> Result<PciInfo, PciInfoError> {
    // DINFOFORCE is deliberately not used: it would attach drivers and
    // requires root privileges.
    let root = unsafe { di_init(c"/".as_ptr(), DINFOSUBTREE | DINFOPROP) };

    if root.is_null() {
        return Err(PciInfoError::IoError(Box::new(
            io::Error::last_os_error().kind(),
        )));
    }

    let snapshot = Snapshot(root);
    let mut pci_info = PciInfo::empty();

    // Iterative depth-first walk to avoid unbounded recursion
    let mut stack = vec![snapshot.0];

    while let Some(node) = stack.pop() {
        unsafe {
            // Children are pushed in reverse so that they are visited (and
            // devices reported) in device tree order
            let first = stack.len();
            let mut child = di_child_node(node);
            while !child.is_null() {
                stack.push(child);
                child = di_sibling_node(child);
            }
            stack[first..].reverse();

            process_node(node, &mut pci_info);
        }
    }

    Ok(pci_info)
}

/// Reads the first value of an integer property, if present
unsafe fn prop_int(node: DiNode, name: &CStr) -> Option<u32> {
    let mut data: *const c_int = std::ptr::null();
    let count = di_prop_lookup_ints(DDI_DEV_T_ANY, node, name.as_ptr(), &mut data);

    if count >= 1 && !data.is_null() {
        Some(*data as u32)
    } else {
        None
    }
}

unsafe fn process_node(node: DiNode, pci_info: &mut PciInfo) {
    // Every PCI function node carries these properties (IEEE 1275 PCI
    // binding); nexus and non-PCI nodes do not.
    let (Some(vendor_id), Some(device_id), Some(class_code)) = (
        prop_int(node, c"vendor-id"),
        prop_int(node, c"device-id"),
        prop_int(node, c"class-code"),
    ) else {
        return;
    };

    let (Ok(vendor_id), Ok(device_id)) = (u16::try_from(vendor_id), u16::try_from(device_id))
    else {
        pci_info.push_error(PciDeviceEnumerationError::new(
            PciDeviceEnumerationErrorImpact::Device,
            PciInfoError::ParseError(
                format!("vendor/device id out of range: {vendor_id:#x}:{device_id:#x}").into(),
            ),
        ));
        return;
    };

    // The first cell of the first `reg` entry is phys.hi, which has the
    // form `npt000ss bbbbbbbb dddddfff rrrrrrrr`.
    let location = match prop_int(node, c"reg") {
        Some(phys_hi) => PciLocation::with_bdf(
            ((phys_hi >> 16) & 0xFF) as u8,
            ((phys_hi >> 11) & 0x1F) as u8,
            ((phys_hi >> 8) & 0x07) as u8,
        ),
        None => Err(PciInfoError::ValueNotFound(Some("reg".into()))),
    };

    // PCI-to-PCI bridges have no subsystem ids in their header
    let (sub_v, sub_d) = match (
        prop_int(node, c"subsystem-vendor-id"),
        prop_int(node, c"subsystem-id"),
    ) {
        (Some(v), Some(d)) if v != 0 && d != 0 => (Some(v as u16), Some(d as u16)),
        _ => (None, None),
    };

    let mut revision = PropertyResult::default();
    match prop_int(node, c"revision-id") {
        Some(rev) => revision.set_res_cast(Ok(rev)),
        None => revision.set_err(PciInfoError::ValueNotFound(Some("revision-id".into()))),
    }

    let driver = di_driver_name(node);
    let os_driver = if driver.is_null() {
        None
    } else {
        Some(CStr::from_ptr(driver).to_string_lossy().into_owned())
    };

    pci_info.push_device(PciDevice::new(
        vendor_id,
        device_id,
        PciDeviceProperties {
            location: PropertyResult::with_res(location),
            subsystem_vendor_id: PropertyResult::with_val(sub_v),
            subsystem_device_id: PropertyResult::with_val(sub_d),
            revision,
            device_class: PropertyResult::with_val((class_code >> 16) as u8),
            device_subclass: PropertyResult::with_val((class_code >> 8) as u8),
            device_iface: PropertyResult::with_val(class_code as u8),
            os_driver: PropertyResult::with_val(os_driver),
            ..Default::default()
        },
    ));
}
