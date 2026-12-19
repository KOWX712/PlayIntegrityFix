// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix multi-ABI extensions)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Low-level OS & bionic interop helpers (multi-ABI: arm64-v8a, armeabi-v7a, x86_64).

use std::{
    ffi::{CStr, c_char, c_int, c_long, c_uint, c_void},
    fs, io,
    os::fd::{FromRawFd, OwnedFd, RawFd},
};

/// Signature of bionic's `const prop_info* __system_property_find(const char* name)`.
pub type FnSystemPropertyFind = unsafe extern "C" fn(*const c_char) -> *const c_void;

/// Resolves a symbol via `dlsym(RTLD_DEFAULT, name)`.
///
/// Uses `libc::RTLD_DEFAULT` which correctly resolves to `0xffffffff` on 32-bit
/// Android (`armeabi-v7a`) and `0` on 64-bit Android (`arm64-v8a`, `x86_64`).
unsafe fn dlsym_default(name: &CStr) -> Option<*mut c_void> {
    let sym = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if sym.is_null() { None } else { Some(sym) }
}

/// Resolves bionic's `__system_property_find` function pointer.
pub fn system_property_find() -> Option<FnSystemPropertyFind> {
    let sym = unsafe { dlsym_default(c"__system_property_find") }?;
    Some(unsafe { std::mem::transmute::<*mut c_void, FnSystemPropertyFind>(sym) })
}

/// Checks whether a process with `pid` currently exists using `kill(pid, 0)`.
/// `pid == 0` always returns `false` (would otherwise target the caller's process group).
pub fn process_exists(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let ret = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if ret == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Reads field 22 (`starttime`, in clock ticks) from `/proc/<pid>/stat`.
/// Used alongside `pid` to distinguish the original process from a recycled PID.
pub fn process_start_time(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let tail = stat.get(stat.rfind(')')? + 1..)?;
    tail.split_whitespace().nth(19)?.parse::<u64>().ok()
}

/// Returns true if `(pid, start_time)` still refers to the live process.
pub fn process_alive(pid: u32, start_time: Option<u64>) -> bool {
    if !process_exists(pid) {
        return false;
    }
    match start_time {
        Some(expected) => process_start_time(pid).is_none_or(|now| now == expected),
        None => true,
    }
}

/// Reads the argv[0] process name from `/proc/<pid>/cmdline` (Android app `nice_name`).
pub fn process_cmdline_name(pid: u32) -> Option<String> {
    let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let first = bytes.split(|&b| b == 0).next()?;
    let name = std::str::from_utf8(first).ok()?.trim_end();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Returns true if `name` is an Android app/process `nice_name` that is safe to target
/// with `SIGKILL` on config change (never kernel threads, native paths, or core daemons).
pub fn is_killable_app_name(name: &str) -> bool {
    if name.is_empty() || name.contains('/') || name.starts_with('[') {
        return false;
    }
    !matches!(
        name,
        "init"
            | "system_server"
            | "zygote"
            | "zygote64"
            | "webview_zygote"
            | "usap32"
            | "usap64"
            | "adbd"
            | "ksud"
            | "magiskd"
            | "zygiskd"
    )
}

/// Lists all currently running killable app processes `(pid, nice_name)` from `/proc`.
pub fn list_running_app_processes() -> Vec<(u32, String)> {
    let self_pid = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if pid <= 1 || pid == self_pid {
            continue;
        }
        let Some(name) = process_cmdline_name(pid) else {
            continue;
        };
        if is_killable_app_name(&name) {
            out.push((pid, name));
        }
    }
    out
}

/// Sends `SIGKILL` to `pid` (refusing PID <= 1 or self).
pub fn kill_process_sigkill(pid: u32) -> io::Result<()> {
    if pid <= 1 || pid == std::process::id() {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    let ret = unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    if ret == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// `pidfd_open(2)` syscall number — verified `434` on aarch64, arm EABI, and x86_64.
const SYS_PIDFD_OPEN: c_long = 434;

/// Opens a `pidfd` for `pid` via raw `syscall(SYS_pidfd_open, pid, 0)`.
///
/// Using raw `syscall()` instead of bionic's `pidfd_open()` wrapper keeps compatibility
/// with Android 8–10 (`minSdk = 26`; bionic wrapper was introduced in API 31) and
/// automatically detects custom-kernel backports via `ENOSYS`.
pub fn pidfd_open(pid: u32) -> io::Result<OwnedFd> {
    let fd = unsafe { libc::syscall(SYS_PIDFD_OPEN, pid as c_int, 0 as c_uint) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}

/// Issues `FUTEX_WAKE` on a 32-bit atomic word (used by `prop_area` serial publication).
///
/// # Safety
/// `addr` must point to a valid, 4-byte-aligned `u32` inside a mapped region.
pub unsafe fn futex_wake(addr: *const u32) {
    unsafe {
        libc::syscall(
            libc::SYS_futex,
            addr,
            libc::FUTEX_WAKE,
            i32::MAX,
            std::ptr::null::<libc::timespec>(),
        );
    }
}

/// Acquires an exclusive advisory `flock` on `fd`, retrying on `EINTR`.
pub fn flock_exclusive(fd: RawFd) -> io::Result<()> {
    loop {
        let ret = unsafe { libc::flock(fd, libc::LOCK_EX) };
        if ret == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

/// Releases an advisory `flock` on `fd`.
pub fn flock_unlock(fd: RawFd) {
    let _ = unsafe { libc::flock(fd, libc::LOCK_UN) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_exists_and_start_time_work_for_self() {
        let me = std::process::id();
        assert!(process_exists(me));
        assert!(!process_exists(0));
        let st = process_start_time(me);
        assert!(st.is_some());
        assert!(process_alive(me, st));
        assert!(!process_alive(me, Some(st.unwrap().wrapping_add(1))));
    }

    #[test]
    fn killable_app_name_protects_system_and_native_processes() {
        assert!(is_killable_app_name("com.google.android.gms.unstable"));
        assert!(is_killable_app_name("com.android.vending:background"));
        assert!(!is_killable_app_name(""));
        assert!(!is_killable_app_name("system_server"));
        assert!(!is_killable_app_name("zygote64"));
        assert!(!is_killable_app_name("/system/bin/sh"));
        assert!(!is_killable_app_name("[kworker/0:0]"));
    }
}
