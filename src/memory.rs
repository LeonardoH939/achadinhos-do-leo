use std::ffi::c_void;

#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub physical_total_bytes: u64,
    pub physical_available_bytes: u64,
    pub commit_limit_bytes: u64,
    pub commit_available_bytes: u64,
}

impl MemorySnapshot {
    pub fn page_file_capacity_bytes(self) -> u64 {
        self.commit_limit_bytes
            .saturating_sub(self.physical_total_bytes)
    }
}

#[cfg(windows)]
mod win32 {
    use super::*;

    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCountersEx,
            size: u32,
        ) -> i32;
    }

    pub fn system_snapshot() -> Option<MemorySnapshot> {
        let mut status = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };

        // SAFETY: status points to a correctly sized MEMORYSTATUSEX structure.
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok == 0 {
            return None;
        }

        Some(MemorySnapshot {
            physical_total_bytes: status.ull_total_phys,
            physical_available_bytes: status.ull_avail_phys,
            commit_limit_bytes: status.ull_total_page_file,
            commit_available_bytes: status.ull_avail_page_file,
        })
    }

    pub fn process_private_bytes(process_id: u32) -> Option<u64> {
        // PROCESS_QUERY_INFORMATION | PROCESS_VM_READ
        const ACCESS: u32 = 0x0400 | 0x0010;

        // SAFETY: OpenProcess is called with the PID supplied by Child::id().
        let handle = unsafe { OpenProcess(ACCESS, 0, process_id) };
        if handle.is_null() {
            return None;
        }

        let mut counters = ProcessMemoryCountersEx {
            cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
            page_fault_count: 0,
            peak_working_set_size: 0,
            working_set_size: 0,
            quota_peak_paged_pool_usage: 0,
            quota_paged_pool_usage: 0,
            quota_peak_non_paged_pool_usage: 0,
            quota_non_paged_pool_usage: 0,
            pagefile_usage: 0,
            peak_pagefile_usage: 0,
            private_usage: 0,
        };

        // SAFETY: handle is valid and counters has the required EX structure layout.
        let ok = unsafe {
            GetProcessMemoryInfo(
                handle,
                &mut counters,
                std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
            )
        };
        // SAFETY: handle was returned by OpenProcess and is closed exactly once.
        unsafe { CloseHandle(handle) };

        if ok == 0 {
            None
        } else {
            Some(counters.private_usage as u64)
        }
    }
}

#[cfg(windows)]
pub fn system_snapshot() -> Option<MemorySnapshot> {
    win32::system_snapshot()
}

#[cfg(not(windows))]
pub fn system_snapshot() -> Option<MemorySnapshot> {
    None
}

#[cfg(windows)]
pub fn process_private_bytes(process_id: u32) -> Option<u64> {
    win32::process_private_bytes(process_id)
}

#[cfg(not(windows))]
pub fn process_private_bytes(_process_id: u32) -> Option<u64> {
    None
}
