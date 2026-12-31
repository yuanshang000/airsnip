// SPDX-License-Identifier: GPL-3.0-only
//! WebView2 进程组观测与释放（ADR 0072）：按 Environment 列出的进程组统计
//! Private Bytes（`PrivateUsage`）与 Working Set（分列），恢复/退出时等待并清理残留进程。

use std::mem::size_of;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess,
};
use windows::core::Interface;

use super::diag;

/// 进程组快照（Private Bytes 与 Working Set 分开记录，不混为一项）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupSnapshot {
    pub count: usize,
    pub private_bytes: u64,
    pub working_set: u64,
}

/// 当前 Environment 关联的 WebView2 进程 PID 列表。
pub fn pids(env: &ICoreWebView2Environment) -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(env8) = env.cast::<ICoreWebView2Environment8>() else {
            return out;
        };
        let Ok(coll) = env8.GetProcessInfos() else {
            return out;
        };
        let mut count = 0u32;
        if coll.Count(&mut count).is_err() {
            return out;
        }
        for i in 0..count {
            if let Ok(info) = coll.GetValueAtIndex(i) {
                let mut pid = 0i32;
                if info.ProcessId(&mut pid).is_ok() && pid > 0 {
                    out.push(pid as u32);
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// 进程是否仍存活。
fn alive(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        ok && code == 259 // STILL_ACTIVE
    }
}

/// 读取单进程 Private Bytes / Working Set。
fn mem(pid: u32) -> Option<(u64, u64)> {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok = GetProcessMemoryInfo(
            h,
            &mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            pmc.cb,
        )
        .is_ok();
        let _ = CloseHandle(h);
        ok.then_some((pmc.PrivateUsage as u64, pmc.WorkingSetSize as u64))
    }
}

/// 采样整个 WebView2 进程组（Browser/Renderer/GPU/Utility 等全部列出）。
pub fn snapshot(env: &ICoreWebView2Environment) -> GroupSnapshot {
    let list = pids(env);
    let mut snap = GroupSnapshot {
        count: 0,
        private_bytes: 0,
        working_set: 0,
    };
    for pid in list {
        if let Some((p, w)) = mem(pid) {
            snap.count += 1;
            snap.private_bytes += p;
            snap.working_set += w;
        }
    }
    snap
}

/// 记录一次进程组内存快照到语音日志（只在状态切换时调用）。
pub fn log_snapshot(tag: &str, env: Option<&ICoreWebView2Environment>) {
    let Some(env) = env else {
        diag::log("memory", &format!("tag={tag} count=0 private_bytes=0 working_set=0"));
        return;
    };
    let s = snapshot(env);
    diag::log(
        "memory",
        &format!(
            "tag={tag} count={} private_bytes={} working_set={}",
            s.count, s.private_bytes, s.working_set
        ),
    );
}

/// 有界等待进程组退出（仅用于崩溃恢复 / 应用退出，非稳态轮询）。
pub fn wait_exit(pids: &[u32], timeout_ms: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        if !pids.iter().any(|p| alive(*p)) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// 终止仍残留的进程（仅在等待超时后调用，保证不留下孤儿进程/双实例）。
pub fn terminate(pids: &[u32]) {
    for pid in pids {
        if !alive(*pid) {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, *pid) {
                let _ = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
            }
        }
    }
}

/// 关闭后确认旧进程组退出：`gone` 为 true 表示已无残留。
pub fn ensure_gone(pids: &[u32], timeout_ms: u64) -> bool {
    if wait_exit(pids, timeout_ms) {
        return true;
    }
    terminate(pids);
    wait_exit(pids, 800)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exited_pid_is_not_alive() {
        // 当前进程已退出后不存在可查 PID；用明显不存在的 PID 验证 alive 返回 false。
        assert!(!alive(0x7FFF_FFFE));
    }

    #[test]
    fn wait_exit_on_empty_or_dead_is_immediate() {
        assert!(wait_exit(&[], 10));
        assert!(wait_exit(&[0x7FFF_FFFE], 10));
        assert!(ensure_gone(&[0x7FFF_FFFE], 10));
    }
}
