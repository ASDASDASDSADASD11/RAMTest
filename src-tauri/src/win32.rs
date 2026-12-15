//! The handful of Win32 calls the engine host needs: CPU affinity, a worker
//! priority boost, the process commit size, and the beeps.
//!
//! The bindings are declared here instead of taken from a bindings crate: the
//! surface is six stable kernel32 exports, and declaring them keeps the build
//! from breaking when a bindings crate changes a signature between releases.
//! Every call is optional: a failure is reported as `false` or `None`, never
//! as a panic, and the engine runs without any of them.

#![allow(dead_code)]

/// THREAD_PRIORITY_ABOVE_NORMAL.
const PRIORITY_ABOVE_NORMAL: i32 = 1;
/// MB_ICONERROR.
const BEEP_ERROR: u32 = 0x0000_0010;
/// MB_ICONASTERISK.
const BEEP_INFORMATION: u32 = 0x0000_0040;

#[cfg(windows)]
mod bindings {
    use super::*;

    pub type Handle = *mut core::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    pub struct ProcessMemoryCounters {
        pub cb: u32,
        pub page_fault_count: u32,
        pub peak_working_set_size: usize,
        pub working_set_size: usize,
        pub quota_peak_paged_pool_usage: usize,
        pub quota_paged_pool_usage: usize,
        pub quota_peak_non_paged_pool_usage: usize,
        pub quota_non_paged_pool_usage: usize,
        pub pagefile_usage: usize,
        pub peak_pagefile_usage: usize,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct MemoryStatusEx {
        pub length: u32,
        pub memory_load: u32,
        pub total_physical: u64,
        pub available_physical: u64,
        pub total_page_file: u64,
        pub available_page_file: u64,
        pub total_virtual: u64,
        pub available_virtual: u64,
        pub available_extended_virtual: u64,
    }

    /// MEMORY_BASIC_INFORMATION, used to learn how large a mapped view is.
    #[repr(C)]
    #[derive(Default)]
    pub struct MemoryBasicInformation {
        pub base_address: usize,
        pub allocation_base: usize,
        pub allocation_protect: u32,
        pub partition_id: u16,
        pub reserved: u16,
        pub region_size: usize,
        pub state: u32,
        pub protect: u32,
        pub kind: u32,
        pub reserved2: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetCurrentThread() -> Handle;
        pub fn GetCurrentProcess() -> Handle;
        pub fn SetThreadAffinityMask(thread: Handle, mask: usize) -> usize;
        pub fn SetThreadPriority(thread: Handle, priority: i32) -> i32;
        pub fn GetProcessMemoryInfo(
            process: Handle,
            counters: *mut ProcessMemoryCounters,
            length: u32,
        ) -> i32;
        pub fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
        pub fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
        pub fn MapViewOfFile(
            mapping: Handle,
            access: u32,
            offset_high: u32,
            offset_low: u32,
            bytes: usize,
        ) -> *const core::ffi::c_void;
        pub fn UnmapViewOfFile(base: *const core::ffi::c_void) -> i32;
        pub fn CloseHandle(handle: Handle) -> i32;
        pub fn VirtualQuery(
            address: *const core::ffi::c_void,
            information: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
        pub fn MessageBeep(kind: u32) -> i32;
    }
}

#[cfg(windows)]
pub use bindings::*;

/// Pin the calling thread to the logical processors in `mask`.
#[cfg(windows)]
pub fn pin_current_thread(mask: usize) -> bool {
    unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) != 0 }
}

#[cfg(not(windows))]
pub fn pin_current_thread(_mask: usize) -> bool {
    // Affinity is a Windows control here; elsewhere the engine still runs,
    // and the settings page says so.
    false
}

/// Raise the calling thread one step above normal, so a worker is not
/// preempted by background work while it measures.
#[cfg(windows)]
pub fn raise_current_thread_priority() -> bool {
    unsafe { SetThreadPriority(GetCurrentThread(), PRIORITY_ABOVE_NORMAL) != 0 }
}

#[cfg(not(windows))]
pub fn raise_current_thread_priority() -> bool {
    false
}

/// Bytes this process has committed, as Windows counts it (the working set).
#[cfg(windows)]
pub fn working_set_bytes() -> Option<u64> {
    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 {
        None
    } else {
        Some(counters.working_set_size as u64)
    }
}

#[cfg(not(windows))]
pub fn working_set_bytes() -> Option<u64> {
    None
}

/// Physical memory and page file totals straight from Windows, used where the
/// engine's own snapshot is not enough.
#[cfg(windows)]
pub fn memory_status() -> Option<(u64, u64)> {
    let mut status = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        None
    } else {
        Some((status.total_physical, status.available_physical))
    }
}

#[cfg(not(windows))]
pub fn memory_status() -> Option<(u64, u64)> {
    None
}

/// The error beep: one, not a loop, and only when the settings ask for it.
pub fn beep_error() {
    #[cfg(windows)]
    unsafe {
        MessageBeep(BEEP_ERROR);
    }
}

pub fn beep_information() {
    #[cfg(windows)]
    unsafe {
        MessageBeep(BEEP_INFORMATION);
    }
}
