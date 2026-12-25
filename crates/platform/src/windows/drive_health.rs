// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What a drive says about its own health (#42): an NVMe disk's health log page, a SATA disk's
//! SMART attributes, and the ways both refuse.
//!
//! Asked for on the drive page, never in the background: every one of these calls wakes a disk
//! that may have been idle, and some of them wait on a drive that has stopped answering. A call
//! that fails is a state of its own, not an error to log and forget: Windows asks for an
//! administrator for anything that reads a disk's own log, a USB bridge passes the call on or
//! doesn't, and a virtual disk has no disk behind it to ask. Each of those comes back as a
//! [`HealthError`] the page can say out loud.
//!
//! The bytes are read here and understood in `crate::drive_health`, which is where the rules are
//! tested: this module only gets them.

use std::path::Path;

use arke_core::wide;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeNvme, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage,
    ProtocolTypeNvme, PropertyStandardQuery, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
    STORAGE_PROTOCOL_SPECIFIC_DATA, StorageAdapterProtocolSpecificProperty, StorageDeviceProperty,
};
use windows::core::PCWSTR;

use crate::drive_health::{Health, HealthError, NvmeHealth};
use crate::windows::eject::{bus_type, letter};

/// The NVMe health information log page.
const NVME_HEALTH_LOG: u32 = 0x02;

/// What the drive at `root` (`C:\`) says about itself, asked for now.
///
/// The volume is asked which physical disk it is on, then that disk is opened for reading and
/// asked: NVMe disks for their health log page, anything else for its SMART attributes. A drive
/// that answers neither is [`HealthError::NotSupported`], which the page says rather than drawing
/// a healthy disk.
pub fn read(root: &Path) -> Result<Health, HealthError> {
    let Some(c) = letter(root) else {
        return Err(HealthError::NotSupported);
    };
    let volume = open(&format!(r"\\.\{c}:"), 0)?;
    let disk = device_number(&volume).ok_or(HealthError::NotSupported)?;
    let physical = open(&format!(r"\\.\PhysicalDrive{disk}"), GENERIC_READ.0)?;
    let bus = bus_type(&physical).unwrap_or_default();
    if bus == BusTypeNvme {
        return nvme(&physical).map(Health::nvme);
    }
    // TODO(#42): a SATA disk's SMART attributes (IOCTL_ATA_PASS_THROUGH, SMART READ DATA), read
    // into `AtaSmart`. Until that call is written and checked on a real disk, a disk that isn't
    // NVMe is reported as one this build can't ask: saying "not supported" is true of this build,
    // and it is the only honest thing left rather than drawing a healthy disk.
    Err(HealthError::NotSupported)
}

/// Opens `path` with `access`, asking only to share it: a drive that is in use is still asked
/// about, as CrystalDiskInfo and Windows' own tools do.
fn open(path: &str, access: u32) -> Result<HANDLE, HealthError> {
    let name = wide(path);
    // SAFETY: name is NUL-terminated and outlives the call.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    handle.map_err(|err| match err.code().0 as u32 & 0xFFFF {
        // Reading a disk's own log is an administrator's call, as Windows' own tools say.
        code if code == ERROR_ACCESS_DENIED.0 => HealthError::NeedsElevation,
        // A bridge, a card reader or a virtual disk that answers no call at all.
        code if code == 1 || code == 50 || code == 87 => HealthError::NotSupported,
        _ => HealthError::Failed(err.message()),
    })
}

/// The physical disk number the volume is on (`\\.\PhysicalDrive<n>`).
fn device_number(volume: &HANDLE) -> Option<u32> {
    let mut number = STORAGE_DEVICE_NUMBER {
        DeviceType: 0,
        DeviceNumber: 0,
        PartitionNumber: 0,
    };
    let mut returned = 0u32;
    // SAFETY: the output buffer is a full STORAGE_DEVICE_NUMBER and the call only writes it.
    let ok = unsafe {
        DeviceIoControl(
            *volume,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&raw mut number).cast()),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&raw mut returned),
            None,
        )
    }
    .is_ok();
    (ok && returned as usize >= size_of::<STORAGE_DEVICE_NUMBER>()).then_some(number.DeviceNumber)
}

/// The NVMe health log page, read through the storage protocol query.
fn nvme(disk: &HANDLE) -> Result<NvmeHealth, HealthError> {
    // The query is the property, then the protocol it is asked of; the page comes back in the
    // buffer after the descriptor that heads it.
    let page_len = 512usize;
    let mut query = [0u8; 512];
    let header = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageAdapterProtocolSpecificProperty,
        QueryType: PropertyStandardQuery,
        ..STORAGE_PROPERTY_QUERY::default()
    };
    // SAFETY: the header is written into a buffer at least its size, and both are plain bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const header).cast::<u8>(),
            query.as_mut_ptr(),
            size_of::<STORAGE_PROPERTY_QUERY>(),
        );
    }
    let protocol = STORAGE_PROTOCOL_SPECIFIC_DATA {
        ProtocolType: ProtocolTypeNvme,
        DataType: NVMeDataTypeLogPage.0 as u32,
        ProtocolDataRequestValue: NVME_HEALTH_LOG,
        ProtocolDataRequestSubValue: 0,
        ProtocolDataOffset: size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32,
        ProtocolDataLength: page_len as u32,
        FixedProtocolReturnData: 0,
        ProtocolDataRequestSubValue2: 0,
        ProtocolDataRequestSubValue3: 0,
        ProtocolDataRequestSubValue4: 0,
    };
    // SAFETY: the protocol follows the query in the same buffer, and the buffer is large enough
    // for both.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const protocol).cast::<u8>(),
            query
                .as_mut_ptr()
                .add(size_of::<STORAGE_PROPERTY_QUERY>()),
            size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>(),
        );
    }
    let mut out = vec![0u8; 4096];
    let mut returned = 0u32;
    // SAFETY: input and output buffers are valid for the call with their sizes given; synchronous.
    let ok = unsafe {
        DeviceIoControl(
            *disk,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(query.as_ptr().cast()),
            (size_of::<STORAGE_PROPERTY_QUERY>() + size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>())
                as u32,
            Some(out.as_mut_ptr().cast()),
            out.len() as u32,
            Some(&raw mut returned),
            None,
        )
    };
    ok.map_err(|err| match err.code().0 as u32 & 0xFFFF {
        code if code == ERROR_ACCESS_DENIED.0 => HealthError::NeedsElevation,
        code if code == 1 || code == 50 || code == 87 => HealthError::NotSupported,
        _ => HealthError::Failed(err.message()),
    })?;
    // The answer is the descriptor, then the page itself.
    let at = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>();
    let page = out.get(at..at + page_len).unwrap_or_default();
    Ok(NvmeHealth::read(page))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path that is no drive has nothing to ask, whatever the system this runs on.
    #[test]
    fn a_path_that_is_no_drive_asks_nothing() {
        assert_eq!(
            read(Path::new(r"\\nas\media")).err(),
            Some(HealthError::NotSupported)
        );
    }

    /// The system drive answers, one way or the other, and a drive that refuses says why rather
    /// than pretending to be well.
    #[test]
    fn the_system_drive_answers_or_says_why() {
        let mut root = std::env::var_os("SystemDrive").expect("a system drive");
        root.push("\\");
        match read(Path::new(&root)) {
            Ok(health) => assert!(health.says_anything() || health.verdict() != crate::drive_health::Verdict::Good),
            Err(HealthError::NeedsElevation | HealthError::NotSupported | HealthError::Failed(_)) => {}
        }
    }
}
