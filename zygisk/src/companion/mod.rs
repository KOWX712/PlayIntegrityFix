// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

//! Root companion request handler: cached config/DEX loader, dynamic `module.prop`,
//! and live process monitoring.

pub mod module_prop;
pub mod monitor;

use std::{
    fs,
    os::unix::{fs::MetadataExt, net::UnixStream},
    path::Path,
    sync::{Mutex, OnceLock},
};

use crate::{
    config::PifConfig,
    ipc::{
        Command, InjectResult, LookupPayload, configure_stream_timeouts, read_str, read_u8,
        read_u32, write_bool, write_payload,
    },
    logging, pif_error, pif_info,
};

use self::{
    module_prop::{ModuleProp, ModuleStatus},
    monitor::ProcessMonitor,
};

pub const MODULE_DIR: &str = "/data/adb/modules/playintegrityfix";
pub const DEX_PATH: &str = "/data/adb/modules/playintegrityfix/classes.dex";
pub const STATE_FILE: &str = "/data/adb/modules/playintegrityfix/.active_pids";

pub const CONFIG_DIR: &str = "/data/adb/modules_config/playintegrityfix";
pub const CONFIG_PATH: &str = "/data/adb/modules_config/playintegrityfix/pif.prop";
pub const USER_CONFIG_PATH: &str = "/data/adb/modules_config/playintegrityfix/pif.config.prop";
pub const SCRIPT_ONLY_FLAG: &str = "/data/adb/modules_config/playintegrityfix/script_only";

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    ino: u64,
    size: u64,
    mtime: i64,
    mtime_nsec: i64,
}

impl FileStamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            ino: meta.ino(),
            size: meta.size(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
        })
    }
}

struct CachedConfig {
    stamp: (FileStamp, FileStamp),
    config: PifConfig,
}

struct CachedDex {
    stamp: FileStamp,
    bytes: Vec<u8>,
}

static MODULE_PROP: OnceLock<ModuleProp> = OnceLock::new();
static MONITOR: OnceLock<ProcessMonitor> = OnceLock::new();
static CONFIG_CACHE: Mutex<Option<CachedConfig>> = Mutex::new(None);
static DEX_CACHE: Mutex<Option<CachedDex>> = Mutex::new(None);

fn module_prop() -> &'static ModuleProp {
    MODULE_PROP.get_or_init(|| {
        ModuleProp::new(MODULE_DIR, SCRIPT_ONLY_FLAG, CONFIG_PATH, USER_CONFIG_PATH)
    })
}

fn monitor() -> &'static ProcessMonitor {
    MONITOR.get_or_init(|| ProcessMonitor::new(STATE_FILE, MODULE_DIR, CONFIG_DIR, module_prop()))
}

fn load_config_cached() -> Option<PifConfig> {
    let pif_path = Path::new(CONFIG_PATH);
    let user_cfg_path = Path::new(USER_CONFIG_PATH);
    let stamp = (FileStamp::of(pif_path)?, FileStamp::of(user_cfg_path)?);

    let mut guard = CONFIG_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.as_ref()
        && cached.stamp == stamp
    {
        return Some(cached.config.clone());
    }

    let pif_text = fs::read_to_string(pif_path).ok()?;
    let cfg_text = fs::read_to_string(user_cfg_path).ok()?;
    let config = PifConfig::parse_layered(&pif_text, &cfg_text);
    pif_info!(
        "[COMPANION] loaded pif.prop + pif.config.prop ({} global build field(s), {} global prop override(s), {} target(s))",
        config.globals.len(),
        config.global_prop_overrides.len(),
        config.targets.len()
    );
    *guard = Some(CachedConfig {
        stamp,
        config: config.clone(),
    });
    Some(config)
}

fn load_dex_cached() -> Option<Vec<u8>> {
    let path = Path::new(DEX_PATH);
    let stamp = FileStamp::of(path)?;

    let mut guard = DEX_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.as_ref()
        && cached.stamp == stamp
    {
        return Some(cached.bytes.clone());
    }

    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    *guard = Some(CachedDex {
        stamp,
        bytes: bytes.clone(),
    });
    Some(bytes)
}

/// Companion entry point registered with `zygisk_api::register_companion!`.
pub fn handle_request(stream: &mut UnixStream) {
    logging::init();
    static BANNER_ONCE: std::sync::Once = std::sync::Once::new();
    BANNER_ONCE.call_once(|| logging::log_banner("companion"));
    monitor().ensure_started();

    configure_stream_timeouts(stream);

    let Ok(raw_cmd) = read_u8(stream) else {
        return;
    };
    let Some(cmd) = Command::from_u8(raw_cmd) else {
        let _ = write_bool(stream, false);
        return;
    };

    match cmd {
        Command::BootInit => {
            pif_info!("[COMPANION] BootInit received");
            let synced = monitor().reset_on_boot();
            let _ = write_bool(stream, synced);
        }
        Command::LookupTarget => handle_lookup(stream),
    }
}

fn handle_lookup(stream: &mut UnixStream) {
    let (Ok(pid), Ok(uid), Ok(nice_name)) =
        (read_u32(stream), read_u32(stream), read_str(stream))
    else {
        return;
    };

    let mp = module_prop();
    if mp.is_script_only() {
        mp.sync_status(ModuleStatus::ScriptOnly);
        let _ = write_bool(stream, false);
        return;
    }

    let Some(config) = load_config_cached() else {
        mp.sync_status(ModuleStatus::NoConfig);
        let _ = write_bool(stream, false);
        return;
    };

    if mp.needs_working_sync() {
        monitor().refresh_status();
    }

    let Some(target) = config.resolve_target(&nice_name) else {
        let _ = write_bool(stream, false);
        return;
    };

    let dex_bytes = if target.needs_dex() {
        match load_dex_cached() {
            Some(bytes) => bytes,
            None => {
                pif_error!("[COMPANION] failed to read {DEX_PATH} for {nice_name}");
                monitor().report_failure();
                let _ = write_bool(stream, false);
                return;
            }
        }
    } else {
        Vec::new()
    };

    let payload = LookupPayload { target, dex_bytes };
    if write_bool(stream, true).is_err() || write_payload(stream, &payload).is_err() {
        pif_error!("[COMPANION] failed to send payload to {nice_name} (pid={pid})");
        monitor().report_failure();
        return;
    }

    let Ok(raw_result) = read_u8(stream) else {
        pif_error!("[COMPANION] failed to read inject result from {nice_name} (pid={pid})");
        monitor().report_failure();
        return;
    };

    match InjectResult::from_u8(raw_result) {
        InjectResult::Success => monitor().register_injected(pid, uid, &nice_name),
        InjectResult::Failure => {
            pif_error!("[COMPANION] injection failed in {nice_name} (pid={pid})");
            monitor().report_failure();
        }
        InjectResult::Skipped => monitor().refresh_status(),
    }

    let _ = write_bool(stream, true);
}
