use std::ffi::c_void;

#[derive(Debug, Clone, Copy)]
pub struct MemorySnapshot {
    pub physical_total_bytes: u64,
    pub physical_available_bytes: u64,
    pub commit_limit_bytes: u64,
    pub commit_available_bytes: u64,
}

impl MemorySnapshot {
    /// Estimates active page-file capacity from the system-wide commit limit.
    /// Windows defines the commit limit as physical memory plus page files.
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

    // PERFORMANCE_INFORMATION uses SIZE_T for its counters. Keep the complete
    // C layout so GetPerformanceInfo can return system-wide commit statistics.
    #[repr(C)]
    #[allow(dead_code)]
    struct PerformanceInformation {
        cb: u32,
        commit_total: usize,
        commit_limit: usize,
        commit_peak: usize,
        physical_total: usize,
        physical_available: usize,
        system_cache: usize,
        kernel_total: usize,
        kernel_paged: usize,
        kernel_nonpaged: usize,
        page_size: usize,
        handle_count: u32,
        process_count: u32,
        thread_count: u32,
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
        fn GetPerformanceInfo(
            information: *mut PerformanceInformation,
            size: u32,
        ) -> i32;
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
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return None;
        }

        let mut performance = PerformanceInformation {
            cb: std::mem::size_of::<PerformanceInformation>() as u32,
            commit_total: 0,
            commit_limit: 0,
            commit_peak: 0,
            physical_total: 0,
            physical_available: 0,
            system_cache: 0,
            kernel_total: 0,
            kernel_paged: 0,
            kernel_nonpaged: 0,
            page_size: 0,
            handle_count: 0,
            process_count: 0,
            thread_count: 0,
        };

        // PERFORMANCE_INFORMATION reports system-wide totals. GlobalMemoryStatusEx's
        // page-file members can instead be capped by the calling process.
        // SAFETY: performance points to a correctly sized PERFORMANCE_INFORMATION.
        let has_system_totals = unsafe {
            GetPerformanceInfo(
                &mut performance,
                std::mem::size_of::<PerformanceInformation>() as u32,
            )
        } != 0 && performance.page_size > 0;

        let (physical_total_bytes, physical_available_bytes, commit_limit_bytes, commit_available_bytes) =
            if has_system_totals {
                let page_size = performance.page_size as u64;
                let commit_limit =
                    (performance.commit_limit as u64).saturating_mul(page_size);
                let commit_total =
                    (performance.commit_total as u64).saturating_mul(page_size);

                (
                    (performance.physical_total as u64).saturating_mul(page_size),
                    (performance.physical_available as u64).saturating_mul(page_size),
                    commit_limit,
                    commit_limit.saturating_sub(commit_total),
                )
            } else {
                // Fallback to MEMORYSTATUSEX if PSAPI is unavailable.
                (
                    status.ull_total_phys,
                    status.ull_avail_phys,
                    status.ull_total_page_file,
                    status.ull_avail_page_file,
                )
            };

        Some(MemorySnapshot {
            physical_total_bytes,
            physical_available_bytes,
            commit_limit_bytes,
            commit_available_bytes,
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
