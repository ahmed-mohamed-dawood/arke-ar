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
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_CANCELLED, GENERIC_READ};
use windows::Win32::Storage::FileSystem::{
    BusTypeNvme, CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::Storage::IscsiDisc::{
    ATA_FLAGS_DATA_IN, ATA_FLAGS_DRDY_REQUIRED, ATA_PASS_THROUGH_DIRECT,
    IOCTL_ATA_PASS_THROUGH_DIRECT,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage,
    PropertyStandardQuery, ProtocolTypeNvme, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
    STORAGE_PROTOCOL_SPECIFIC_DATA, StorageAdapterProtocolSpecificProperty,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Owned, PCWSTR};

use crate::drive_health::{AtaSmart, Health, HealthError, NvmeHealth};
use crate::windows::eject::{Handle, bus_type_of, letter};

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
    // The bus decides how it is asked: a disk that doesn't say which bus it is on is asked the
    // way a SATA disk is, the older of the two calls and the one more disks answer.
    if bus_type_of(*physical.0) == Some(BusTypeNvme) {
        return nvme(&physical).map(Health::nvme);
    }
    ata(&physical).map(Health::ata)
}

/// Opens `path` with `access`, asking only to share it: a drive that is in use is still asked
/// about, as CrystalDiskInfo and Windows' own tools do.
fn open(path: &str, access: u32) -> Result<Handle, HealthError> {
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
    let handle = handle.map_err(|err| match err.code().0 as u32 & 0xFFFF {
        // Reading a disk's own log is an administrator's call, as Windows' own tools say.
        code if code == ERROR_ACCESS_DENIED.0 => HealthError::NeedsElevation,
        // A bridge, a card reader or a virtual disk that answers no call at all.
        code if code == 1 || code == 50 || code == 87 => HealthError::NotSupported,
        other => {
            // The system's own message is a sentence in its language about an obscure code, and
            // it reads as nonsense inside ours: the log keeps it, the page gets the code.
            log::warn!("drive health: the call failed with {other:#x}: {err}");
            HealthError::Failed(arke_platform::drive_health::failure_token(other))
        }
    })?;
    // SAFETY: CreateFileW returned a new handle that only this wrapper holds, so it is closed
    // when the wrapper goes.
    Ok(Handle(unsafe { Owned::new(handle) }))
}

/// The physical disk number the volume is on (`\\.\PhysicalDrive<n>`).
fn device_number(volume: &Handle) -> Option<u32> {
    let mut number = STORAGE_DEVICE_NUMBER {
        DeviceType: 0,
        DeviceNumber: 0,
        PartitionNumber: 0,
    };
    let mut returned = 0u32;
    // SAFETY: the output buffer is a full STORAGE_DEVICE_NUMBER and the call only writes it.
    let ok = unsafe {
        DeviceIoControl(
            *volume.0,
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
fn nvme(disk: &Handle) -> Result<NvmeHealth, HealthError> {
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
            query.as_mut_ptr().add(size_of::<STORAGE_PROPERTY_QUERY>()),
            size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>(),
        );
    }
    let mut out = vec![0u8; 4096];
    let mut returned = 0u32;
    // SAFETY: input and output buffers are valid for the call with their sizes given; synchronous.
    let ok = unsafe {
        DeviceIoControl(
            *disk.0,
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
        other => {
            // The system's own message is a sentence in its language about an obscure code, and
            // it reads as nonsense inside ours: the log keeps it, the page gets the code.
            log::warn!("drive health: the call failed with {other:#x}: {err}");
            HealthError::Failed(arke_platform::drive_health::failure_token(other))
        }
    })?;
    // The answer is the descriptor, then the page itself.
    let at = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>();
    let page = out.get(at..at + page_len).unwrap_or_default();
    Ok(NvmeHealth::read(page))
}

/// The SMART READ DATA task file: what a SATA disk is asked to answer with its attribute table.
/// The command is `SMART` (0xB0), its feature `SMART READ DATA` (0xD0), and the "key" in the
/// cylinder registers is what tells a disk the command is really meant (`4F C2`), as the ATA
/// specification has it.
const SMART: u8 = 0xB0;
const SMART_READ_DATA: u8 = 0xD0;
const SMART_KEY: [u8; 2] = [0x4F, 0xC2];

/// A SATA disk's SMART attribute table, read with the ATA pass-through call.
///
/// The table is 512 bytes. A disk on a USB bridge that doesn't pass the call on answers with an
/// error, and one whose driver refuses it is `NotSupported`: both are the page's "this drive
/// doesn't report", not a fault.
fn ata(disk: &Handle) -> Result<AtaSmart, HealthError> {
    let mut table = [0u8; 512];
    let mut request = ATA_PASS_THROUGH_DIRECT {
        Length: size_of::<ATA_PASS_THROUGH_DIRECT>() as u16,
        // The answer comes back into the buffer, and the disk is given time to spin up.
        AtaFlags: (ATA_FLAGS_DRDY_REQUIRED | ATA_FLAGS_DATA_IN) as u16,
        DataTransferLength: table.len() as u32,
        // Seconds: a disk that has stopped answering is given a while, and then let go.
        TimeOutValue: 10,
        DataBuffer: table.as_mut_ptr().cast(),
        CurrentTaskFile: [
            SMART_READ_DATA,
            0x01,
            0x01,
            SMART_KEY[0],
            SMART_KEY[1],
            0xA0,
            SMART,
            0x00,
        ],
        ..ATA_PASS_THROUGH_DIRECT::default()
    };
    let mut returned = 0u32;
    // SAFETY: the request points at a 512-byte buffer that outlives the call, and both are valid
    // for it; synchronous.
    let ok = unsafe {
        DeviceIoControl(
            *disk.0,
            IOCTL_ATA_PASS_THROUGH_DIRECT,
            Some((&raw mut request).cast()),
            size_of::<ATA_PASS_THROUGH_DIRECT>() as u32,
            Some((&raw mut request).cast()),
            size_of::<ATA_PASS_THROUGH_DIRECT>() as u32,
            Some(&raw mut returned),
            None,
        )
    };
    ok.map_err(|err| match err.code().0 as u32 & 0xFFFF {
        code if code == ERROR_ACCESS_DENIED.0 => HealthError::NeedsElevation,
        // A bridge, a virtual disk or a driver that doesn't pass the call on.
        code if code == 1 || code == 50 || code == 87 || code == 1117 => HealthError::NotSupported,
        other => {
            // The system's own message is a sentence in its language about an obscure code, and
            // it reads as nonsense inside ours: the log keeps it, the page gets the code.
            log::warn!("drive health: the call failed with {other:#x}: {err}");
            HealthError::Failed(arke_platform::drive_health::failure_token(other))
        }
    })?;
    Ok(AtaSmart::read(&table))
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
            Ok(health) => assert!(
                health.says_anything() || health.verdict() != crate::drive_health::Verdict::Good
            ),
            Err(
                HealthError::NeedsElevation
                | HealthError::Declined
                | HealthError::NotSupported
                | HealthError::Failed(_),
            ) => {}
        }
    }
}

/// Why the program could not be started again, asking Windows for administrator rights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevationError {
    /// The user said no at the prompt, or closed it: nothing was started.
    Declined,
    /// Windows could not start it at all: no prompt, no run.
    Failed,
}

/// Starts this program again with `args`, asking Windows for administrator rights first (the
/// prompt Windows shows, which the user answers). Returns once that prompt was answered: the run
/// itself goes on in its own process, and what it found it leaves in a file the caller named.
///
/// The drive page uses this for a drive that answers only an administrator (#42): the reading
/// happens in the raised copy, so the window the user is looking at keeps its place.
pub fn relaunch_elevated(args: &[String]) -> Result<(), ElevationError> {
    let exe = std::env::current_exe().map_err(|_| ElevationError::Failed)?;
    // Every argument quoted: a drive root or a folder under a user's profile can hold spaces.
    let params: Vec<String> = args.iter().map(|arg| format!("\"{arg}\"")).collect();
    let verb = wide("runas");
    let program = wide(&exe);
    let parameters = wide(&params.join(" "));
    // SAFETY: the three strings live until the call returns, and a null window and folder are
    // what a call with no owner window takes.
    let started = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(program.as_ptr()),
            PCWSTR(parameters.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // The call answers with a number under 32 for each way it failed; the rest are handles.
    let code = started.0 as usize;
    if code > 32 {
        Ok(())
    } else if code == ERROR_CANCELLED.0 as usize {
        Err(ElevationError::Declined)
    } else {
        Err(ElevationError::Failed)
    }
}
