// See:
// - headers/private/system/device_manager_defs.h (device manager syscalls)
// - headers/os/drivers/device_manager.h and headers/os/drivers/bus/PCI.h
//   (names of the device node attributes)
// - headers/private/drivers/poke.h (the `/dev/misc/poke` driver)
// - src/bin/listdev in the Haiku source tree, which uses the same interface

use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

use crate::pci_headers::{PciCommonHeader, PciSpecializedHeader};
use crate::{
    pci_device::PciDeviceProperties, pci_property_result::PropertyResult, PciDevice, PciInfo,
    PciInfoError, PciLocation,
};

// --- Device manager syscall interface ---------------------------------------

const DEVICE_MANAGER_SYSCALLS: &CStr = c"device_manager";

const DM_GET_ROOT: u32 = 1;
const DM_GET_CHILD: u32 = 2;
const DM_GET_NEXT_CHILD: u32 = 3;
const DM_GET_NEXT_ATTRIBUTE: u32 = 4;

const B_OK: i32 = 0;

const B_STRING_TYPE: u32 = u32::from_be_bytes(*b"CSTR");
const B_UINT8_TYPE: u32 = u32::from_be_bytes(*b"UBYT");
const B_UINT16_TYPE: u32 = u32::from_be_bytes(*b"USHT");
const B_UINT32_TYPE: u32 = u32::from_be_bytes(*b"ULNG");
const B_UINT64_TYPE: u32 = u32::from_be_bytes(*b"ULLG");

const ATTR_STRING_LEN: usize = 255;

/// `device_node_cookie` (an `addr_t`)
type NodeCookie = usize;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawAttrValue {
    data: *mut c_void,
    length: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
union AttrValue {
    ui8: u8,
    ui16: u16,
    ui32: u32,
    ui64: u64,
    string: [c_char; ATTR_STRING_LEN],
    raw: RawAttrValue,
}

/// `struct device_attr_info`
#[repr(C)]
struct DeviceAttrInfo {
    node_cookie: NodeCookie,
    cookie: NodeCookie,
    name: [c_char; ATTR_STRING_LEN],
    type_code: u32,
    value: AttrValue,
}

// --- poke driver interface --------------------------------------------------

const POKE_DEVICE_FULLNAME: &str = "/dev/misc/poke";
const POKE_SIGNATURE: u32 = u32::from_be_bytes(*b"wltp");
const B_DEVICE_OP_CODES_END: c_ulong = 9999;
const POKE_PCI_READ_CONFIG: c_ulong = B_DEVICE_OP_CODES_END + 5;

/// `pci_io_args`
#[repr(C)]
struct PciIoArgs {
    signature: u32,
    bus: u8,
    device: u8,
    function: u8,
    size: u8,
    offset: u8,
    value: u32,
}

// Both are provided by libroot
extern "C" {
    fn _kern_generic_syscall(
        subsystem: *const c_char,
        function: u32,
        buffer: *mut c_void,
        buffer_size: usize,
    ) -> i32;

    // Declared as variadic for compatibility with every Haiku release; newer
    // releases read the 4th argument as the size of the buffer.
    fn ioctl(fd: c_int, op: c_ulong, ...) -> c_int;
}

fn dm_syscall<T>(function: u32, buffer: &mut T) -> i32 {
    unsafe {
        _kern_generic_syscall(
            DEVICE_MANAGER_SYSCALLS.as_ptr(),
            function,
            buffer as *mut T as *mut c_void,
            std::mem::size_of::<T>(),
        )
    }
}

fn dm_root() -> Result<NodeCookie, PciInfoError> {
    let mut cookie: NodeCookie = 0;
    match dm_syscall(DM_GET_ROOT, &mut cookie) {
        B_OK => Ok(cookie),
        _ => Err(PciInfoError::IoError(Box::new(io::ErrorKind::Unsupported))),
    }
}

fn dm_children(node: NodeCookie) -> Vec<NodeCookie> {
    let mut children = Vec::new();
    let mut cookie = node;

    if dm_syscall(DM_GET_CHILD, &mut cookie) != B_OK {
        return children;
    }

    loop {
        children.push(cookie);
        if dm_syscall(DM_GET_NEXT_CHILD, &mut cookie) != B_OK {
            return children;
        }
    }
}

enum AttrVal {
    Int(u64),
    Str(String),
}

/// The attributes of a device node
struct NodeAttrs(Vec<(String, AttrVal)>);

impl NodeAttrs {
    fn read(node: NodeCookie) -> Self {
        let mut attrs = Vec::new();
        // Raw attributes are copied by the kernel into a user buffer; we are
        // not interested in their content, but a valid buffer must be given.
        let mut raw_buffer = [0u8; 256];

        let mut info = DeviceAttrInfo {
            node_cookie: node,
            cookie: 0,
            name: [0; ATTR_STRING_LEN],
            type_code: 0,
            value: AttrValue {
                string: [0; ATTR_STRING_LEN],
            },
        };

        loop {
            info.value.raw = RawAttrValue {
                data: raw_buffer.as_mut_ptr() as *mut c_void,
                length: raw_buffer.len(),
            };

            if dm_syscall(DM_GET_NEXT_ATTRIBUTE, &mut info) != B_OK {
                break;
            }

            let name = c_chars_to_string(&info.name);

            let value = unsafe {
                match info.type_code {
                    B_UINT8_TYPE => AttrVal::Int(info.value.ui8 as u64),
                    B_UINT16_TYPE => AttrVal::Int(info.value.ui16 as u64),
                    B_UINT32_TYPE => AttrVal::Int(info.value.ui32 as u64),
                    B_UINT64_TYPE => AttrVal::Int(info.value.ui64),
                    B_STRING_TYPE => AttrVal::Str(c_chars_to_string(&info.value.string)),
                    _ => continue,
                }
            };

            attrs.push((name, value));
        }

        Self(attrs)
    }

    fn int(&self, name: &str) -> Option<u64> {
        self.0.iter().find_map(|(n, v)| match v {
            AttrVal::Int(i) if n == name => Some(*i),
            _ => None,
        })
    }

    fn str(&self, name: &str) -> Option<&str> {
        self.0.iter().find_map(|(n, v)| match v {
            AttrVal::Str(s) if n == name => Some(s.as_str()),
            _ => None,
        })
    }

    fn u8_attr(&self, name: &'static str) -> Result<u8, PciInfoError> {
        let v = self
            .int(name)
            .ok_or(PciInfoError::ValueNotFound(Some(name.into())))?;
        u8::try_from(v).map_err(|_| PciInfoError::ParseError(format!("{name} = {v}").into()))
    }

    fn u16_attr(&self, name: &'static str) -> Result<u16, PciInfoError> {
        let v = self
            .int(name)
            .ok_or(PciInfoError::ValueNotFound(Some(name.into())))?;
        u16::try_from(v).map_err(|_| PciInfoError::ParseError(format!("{name} = {v}").into()))
    }
}

fn c_chars_to_string(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

// --- Enumeration ------------------------------------------------------------

pub(super) fn enumerate_pci(read_headers: bool) -> Result<PciInfo, PciInfoError> {
    let root = dm_root()?;

    let poke = if read_headers {
        Some(File::open(POKE_DEVICE_FULLNAME).map_err(PciInfoError::from))
    } else {
        None
    };

    let mut pci_info = PciInfo::empty();

    // Iterative depth-first walk to avoid unbounded recursion
    let mut stack = vec![root];

    while let Some(node) = stack.pop() {
        let children = dm_children(node);
        let attrs = NodeAttrs::read(node);

        if attrs.str("device/bus") == Some("pci") {
            process_pci_node(&attrs, &children, poke.as_ref(), &mut pci_info);
        }

        // Children are pushed in reverse so that they are visited (and
        // devices reported) in device tree order
        stack.extend(children.into_iter().rev());
    }

    Ok(pci_info)
}

fn process_pci_node(
    attrs: &NodeAttrs,
    children: &[NodeCookie],
    poke: Option<&Result<File, PciInfoError>>,
    pci_info: &mut PciInfo,
) {
    // Nodes published by the PCI bus manager for each PCI function carry
    // these attributes.
    let (Ok(vendor_id), Ok(device_id)) =
        (attrs.u16_attr("device/vendor"), attrs.u16_attr("device/id"))
    else {
        return;
    };

    let domain = attrs.int("pci/domain");
    let bdf = (
        attrs.u8_attr("pci/bus"),
        attrs.u8_attr("pci/device"),
        attrs.u8_attr("pci/function"),
    );

    let location = match (domain, &bdf) {
        (Some(domain), (Ok(b), Ok(d), Ok(f))) => match u16::try_from(domain) {
            Ok(domain) => PciLocation::with_segment(domain, *b, *d, *f),
            Err(_) => Err(PciInfoError::ParseError(
                format!("pci/domain = {domain}").into(),
            )),
        },
        (None, (Ok(b), Ok(d), Ok(f))) => PciLocation::with_bdf(*b, *d, *f),
        (_, (Err(e), _, _)) | (_, (_, Err(e), _)) | (_, (_, _, Err(e))) => Err(e.clone()),
    };

    let mut device = match poke {
        None => PciDevice::new(
            vendor_id,
            device_id,
            PciDeviceProperties {
                device_class: PropertyResult::with_res(attrs.u8_attr("device/type")),
                device_subclass: PropertyResult::with_res(attrs.u8_attr("device/subtype")),
                device_iface: PropertyResult::with_res(attrs.u8_attr("device/interface")),
                ..Default::default()
            },
        ),
        Some(poke) => {
            let headers = match (poke, &location) {
                (Err(e), _) | (_, Err(e)) => Err(e.clone()),
                (Ok(poke), Ok(location)) => read_headers(poke, location, vendor_id, device_id),
            };

            match headers {
                Ok((header, specialized)) => PciDevice::from_pci_header_result(header, specialized),
                Err(e) => PciDevice::new(
                    vendor_id,
                    device_id,
                    PciDeviceProperties {
                        device_class: PropertyResult::with_res(attrs.u8_attr("device/type")),
                        device_subclass: PropertyResult::with_res(attrs.u8_attr("device/subtype")),
                        device_iface: PropertyResult::with_res(attrs.u8_attr("device/interface")),
                        revision: PropertyResult::with_err(e.clone()),
                        subsystem_vendor_id: PropertyResult::with_err(e.clone()),
                        subsystem_device_id: PropertyResult::with_err(e.clone()),
                        pci_common_header: PropertyResult::with_err(e.clone()),
                        pci_specialized_header: PropertyResult::with_err(e),
                        ..Default::default()
                    },
                ),
            }
        }
    };

    device.properties.location = PropertyResult::with_res(location);
    device.properties.os_driver = PropertyResult::with_val(find_driver(children));

    pci_info.push_device(device);
}

/// Finds the driver attached to a PCI device node, by looking at its
/// children: either a node published by a new-style driver (whose module
/// name is reported) or a "Legacy Driver Reservation" node whose child
/// carries the name of the legacy driver.
fn find_driver(children: &[NodeCookie]) -> Option<String> {
    for &child in children {
        let attrs = NodeAttrs::read(child);

        match attrs.str("device/bus") {
            // a PCI device behind this node, not a driver
            Some("pci") => continue,
            Some("legacy_driver") => {
                for grandchild in dm_children(child) {
                    if let Some(name) = NodeAttrs::read(grandchild).str("legacy_driver") {
                        return Some(name.to_string());
                    }
                }
            }
            _ => {
                if let Some(driver) = attrs.str("device/driver") {
                    return Some(driver.to_string());
                }
            }
        }
    }

    None
}

fn read_config_u32(poke: &File, location: &PciLocation, offset: u8) -> Result<u32, PciInfoError> {
    let mut args = PciIoArgs {
        signature: POKE_SIGNATURE,
        bus: location.bus(),
        device: location.device(),
        function: location.function(),
        size: 4,
        offset,
        value: 0,
    };

    let res = unsafe {
        ioctl(
            poke.as_raw_fd(),
            POKE_PCI_READ_CONFIG,
            &mut args as *mut PciIoArgs as *mut c_void,
            std::mem::size_of::<PciIoArgs>(),
        )
    };

    if res < 0 {
        Err(PciInfoError::IoError(Box::new(
            io::Error::last_os_error().kind(),
        )))
    } else {
        Ok(args.value)
    }
}

fn read_headers(
    poke: &File,
    location: &PciLocation,
    vendor_id: u16,
    device_id: u16,
) -> Result<(PciCommonHeader, Result<PciSpecializedHeader, PciInfoError>), PciInfoError> {
    // The poke driver addresses devices by (virtual) bus number only, which
    // matches the real bus number only in domain 0.
    if location.segment() != 0 {
        return Err(PciInfoError::ValueNotFound(Some(
            "PCI headers of devices outside PCI domain 0".into(),
        )));
    }

    let mut buffer = [0u8; PciCommonHeader::MAX_HEADER_LEN];

    for (i, chunk) in buffer.chunks_exact_mut(4).enumerate() {
        let value = read_config_u32(poke, location, (i * 4) as u8)?;
        chunk.copy_from_slice(&value.to_le_bytes());
    }

    let header = PciCommonHeader::with_bytes(&buffer)?;

    // Sanity check that we read the configuration space of the right device
    if header.vendor_id != vendor_id || header.device_id != device_id {
        return Err(PciInfoError::InconsistentValue(Box::new([
            format!("{vendor_id:04x}:{device_id:04x}"),
            format!("{:04x}:{:04x}", header.vendor_id, header.device_id),
        ])));
    }

    let specialized = PciSpecializedHeader::read_subheader(header.header_type, &buffer, true);

    Ok((header, specialized))
}
