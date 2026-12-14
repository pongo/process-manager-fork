#[cfg(windows)]
pub fn private_working_set(pid: u32) -> Option<u64> {
    use std::mem::size_of;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size,
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };

    // OpenProcess returns an owned handle, and the buffer has the requested EX2 layout.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let handle = OwnedHandle::from_raw_handle(handle.0);
        let success = K32GetProcessMemoryInfo(
            HANDLE(handle.as_raw_handle()),
            std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size,
        )
        .as_bool();
        (success && counters.PrivateWorkingSetSize != usize::MAX)
            .then_some(counters.PrivateWorkingSetSize as u64)
    }
}

#[cfg(not(windows))]
pub fn private_working_set(_pid: u32) -> Option<u64> {
    None
}
