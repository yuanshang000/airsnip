// SPDX-License-Identifier: GPL-3.0-only
//! NFR-002：真实服务测试进程的资源快照；不冒充桌面应用或麦克风验收。

use windows::Win32::{
    Foundation::{CloseHandle, HLOCAL, LocalFree},
    System::{
        Diagnostics::ToolHelp::*,
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::*,
    },
};

pub(super) fn report(label: &str) -> usize {
    unsafe {
        let mut memory = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            memory.cb,
        )
        .unwrap();
        let mut handles = 0;
        GetProcessHandleCount(GetCurrentProcess(), &mut handles).unwrap();
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD | TH32CS_SNAPPROCESS, 0).unwrap();
        let process_id = GetCurrentProcessId();
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut threads = 0;
        let mut own_threads = 0;
        if Thread32First(snapshot, &mut entry).is_ok() {
            loop {
                if entry.th32OwnerProcessID == process_id {
                    threads += 1;
                    if let Ok(thread) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID) {
                        if let Ok(description) = GetThreadDescription(thread) {
                            own_threads +=
                                usize::from(description.to_string().unwrap_or_default().starts_with("airsnip-"));
                            let _ = LocalFree(Some(HLOCAL(description.0.cast())));
                        }
                        let _ = CloseHandle(thread);
                    }
                }
                if Thread32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let mut process = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut children = 0;
        if Process32FirstW(snapshot, &mut process).is_ok() {
            loop {
                children += usize::from(process.th32ParentProcessID == process_id);
                if Process32NextW(snapshot, &mut process).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        eprintln!(
            "resources {label}: private_bytes={} working_set={} threads={threads} airsnip_threads={own_threads} children={children} handles={handles}",
            memory.PrivateUsage, memory.WorkingSetSize
        );
        assert_eq!(children, 0, "native ASR must not spawn helper processes");
        own_threads
    }
}
