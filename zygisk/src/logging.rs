// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 KOWX712

//! Android logcat logger with compile-time `release` vs `release-log` gating.
//!
//! - In standard `release` builds (`not(feature = "verbose-log")`), only errors and
//!   warnings are emitted; `pif_info!` / `pif_debug!` expand to `()` so format strings
//!   and logging code are completely eliminated from the binary.
//! - In `release-log` builds (`feature = "verbose-log"`), all log levels emit to
//!   Android logcat under tag `"PIF"`.

use std::sync::Once;

use log::{Level, LevelFilter, Log, Metadata, Record};

#[cfg(target_os = "android")]
const ANDROID_LOG_VERBOSE: std::ffi::c_int = 2;
#[cfg(target_os = "android")]
const ANDROID_LOG_DEBUG: std::ffi::c_int = 3;
#[cfg(target_os = "android")]
const ANDROID_LOG_INFO: std::ffi::c_int = 4;
#[cfg(target_os = "android")]
const ANDROID_LOG_WARN: std::ffi::c_int = 5;
#[cfg(target_os = "android")]
const ANDROID_LOG_ERROR: std::ffi::c_int = 6;

#[cfg(target_os = "android")]
const LOG_TAG: &std::ffi::CStr = c"PIF";

#[cfg(target_os = "android")]
unsafe extern "C" {
    fn __android_log_write(
        prio: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

pub const VERBOSE_LOG: bool = cfg!(feature = "verbose-log");

struct PifLogger;

impl Log for PifLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        if VERBOSE_LOG {
            metadata.target().starts_with("pif_zygisk") || metadata.level() <= Level::Warn
        } else {
            metadata.level() <= Level::Warn
        }
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        write_log(record.level(), &format!("{}", record.args()));
    }

    fn flush(&self) {}
}

static LOGGER: PifLogger = PifLogger;
static INIT: Once = Once::new();

pub fn init() {
    INIT.call_once(|| {
        let _ = log::set_logger(&LOGGER);
        if VERBOSE_LOG {
            log::set_max_level(LevelFilter::Trace);
        } else {
            log::set_max_level(LevelFilter::Warn);
        }
    });
}

#[cfg(target_os = "android")]
pub fn write_log(level: Level, msg: &str) {
    let prio = match level {
        Level::Error => ANDROID_LOG_ERROR,
        Level::Warn => ANDROID_LOG_WARN,
        Level::Info => ANDROID_LOG_INFO,
        Level::Debug => ANDROID_LOG_DEBUG,
        Level::Trace => ANDROID_LOG_VERBOSE,
    };

    if let Ok(cmsg) = std::ffi::CString::new(msg) {
        unsafe {
            __android_log_write(prio, LOG_TAG.as_ptr(), cmsg.as_ptr());
        }
    } else {
        // Sanitize any interior NUL bytes without panicking.
        let mut bytes: Vec<u8> = msg
            .bytes()
            .map(|b| if b == 0 { b' ' } else { b })
            .collect();
        bytes.push(0);
        unsafe {
            __android_log_write(prio, LOG_TAG.as_ptr(), bytes.as_ptr().cast());
        }
    }
}

#[cfg(not(target_os = "android"))]
pub fn write_log(_level: Level, _msg: &str) {}

/// Emits the startup build banner in `release-log` builds (and serves as a
/// compile-time verification sentinel in `xtask` that verbose logs are absent
/// in standard `release` builds).
#[cfg(feature = "verbose-log")]
pub fn log_banner(role: &str) {
    let version = env!("PIF_MOD_VERSION");
    let git = env!("PIF_GIT_HASH");
    write_log(
        Level::Info,
        &format!("PIF_VERBOSE_LOG_ENABLED: {version} ({git}, release-log) [{role}]"),
    );
}

#[cfg(not(feature = "verbose-log"))]
#[inline(always)]
pub fn log_banner(_role: &str) {}

#[macro_export]
macro_rules! pif_error {
    ($($arg:tt)+) => {
        $crate::logging::write_log(::log::Level::Error, &format!($($arg)+))
    };
}

#[macro_export]
macro_rules! pif_warn {
    ($($arg:tt)+) => {
        $crate::logging::write_log(::log::Level::Warn, &format!($($arg)+))
    };
}

#[cfg(feature = "verbose-log")]
#[macro_export]
macro_rules! pif_info {
    ($($arg:tt)+) => {
        $crate::logging::write_log(::log::Level::Info, &format!($($arg)+))
    };
}

#[cfg(not(feature = "verbose-log"))]
#[macro_export]
macro_rules! pif_info {
    ($($arg:tt)+) => {
        ()
    };
}

#[cfg(feature = "verbose-log")]
#[macro_export]
macro_rules! pif_debug {
    ($($arg:tt)+) => {
        $crate::logging::write_log(::log::Level::Debug, &format!($($arg)+))
    };
}

#[cfg(not(feature = "verbose-log"))]
#[macro_export]
macro_rules! pif_debug {
    ($($arg:tt)+) => {
        ()
    };
}
