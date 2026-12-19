// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix multi-process, inotify & cross-ABI monitor)
// pidfd+epoll watch pattern adapted from Device Faker: https://github.com/Seyud/device_faker

//! Multi-process exit + config/flag `inotify` monitor for immediate `module.prop` updates.
//!
//! - Single background `epoll` thread (0% CPU while idle):
//!   1. `pidfd_open(pid)` per injected process -> wakes immediately on exit/kill.
//!   2. `inotify` on module dir (`update`) and `/data/adb/modules_config/playintegrityfix`
//!      (or its nearest existing parent dir if not created yet) -> wakes immediately when
//!      `pif.prop` or `script_only` is created, edited, or deleted even if no app launches!
//! - Fallback path (kernels without `pidfd_open`, `ENOSYS`): 1 Hz `kill(pid, 0)` + `starttime`
//!   polling only while fallback PIDs are tracked.
//! - Cross-ABI coordination: 64-bit & 32-bit Zygisk companions share a `flock`-locked
//!   `.active_pids` file in the module directory so the count in `module.prop` reflects
//!   the exact total across all ABIs.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, BorrowedFd, OwnedFd},
        unix::fs::MetadataExt,
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rustix::{
    event::{
        EventfdFlags,
        epoll::{self, EventData, EventFlags},
        eventfd,
    },
    fs::inotify,
};

use crate::{
    config::PifConfig,
    pif_info, pif_warn,
    sys::{
        flock_exclusive, flock_unlock, kill_process_sigkill, list_running_app_processes,
        pidfd_open, process_alive, process_start_time,
    },
};

use super::module_prop::{ModuleProp, ModuleStatus};

const WAKE_TOKEN: u64 = 0;
const INOTIFY_TOKEN: u64 = u64::MAX;
const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub struct ProcessMonitor {
    state_file: PathBuf,
    module_dir: PathBuf,
    config_dir: PathBuf,
    mod_prop: &'static ModuleProp,
    last_failed: AtomicBool,
    started: AtomicBool,
    inner: Arc<MonitorInner>,
}

struct MonitorInner {
    /// Epoll fd + wake eventfd + pidfds for tracked processes.
    epoll: Mutex<Option<EpollWatcher>>,
    /// Fallback set for kernels without `pidfd_open` (pid -> start_time).
    poll_pids: Mutex<BTreeMap<u32, Option<u64>>>,
    poll_cv: Condvar,
    poll_thread_started: AtomicBool,
}

struct EpollWatcher {
    epfd: OwnedFd,
    wakefd: OwnedFd,
    pidfds: BTreeMap<u32, OwnedFd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConfigWatchLevel {
    /// Watching `/data/adb/modules_config/playintegrityfix` directly.
    ConfigDir,
    /// Watching `/data/adb/modules_config` waiting for `playintegrityfix` to appear.
    ParentDir,
    /// Watching `/data/adb` waiting for `modules_config` to appear.
    GrandParentDir,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DrainOutcome {
    rearm: bool,
    status_sync: bool,
    prop_rewritten: bool,
    config_changed: bool,
}

struct DiskConfigSnapshot {
    /// Deterministic stamp covering `(script_only, file metadata, content hash)` used to
    /// deduplicate config-change kill sweeps across 64-bit & 32-bit companions.
    stamp: String,
    /// `Some(PifConfig)` when `script_only` is absent and `pif.prop` is readable;
    /// `None` when `script_only` is present or `pif.prop` is missing.
    effective: Option<PifConfig>,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn read_file_stamped(path: &Path) -> Option<(String, String)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let hash = fnv1a_64(text.as_bytes());
    let stamp = format!(
        "{}:{}:{}:{}:{hash:016x}",
        meta.ino(),
        meta.size(),
        meta.mtime(),
        meta.mtime_nsec(),
    );
    Some((stamp, text))
}

fn read_disk_config(config_dir: &Path) -> DiskConfigSnapshot {
    if config_dir.join("script_only").exists() {
        return DiskConfigSnapshot {
            stamp: "script_only".to_string(),
            effective: None,
        };
    }

    let Some((pif_stamp, pif_text)) = read_file_stamped(&config_dir.join("pif.prop")) else {
        return DiskConfigSnapshot {
            stamp: "missing".to_string(),
            effective: None,
        };
    };
    let Some((cfg_stamp, cfg_text)) = read_file_stamped(&config_dir.join("pif.config.prop")) else {
        return DiskConfigSnapshot {
            stamp: "missing".to_string(),
            effective: None,
        };
    };

    let stamp = format!("active:{pif_stamp}|{cfg_stamp}");
    DiskConfigSnapshot {
        stamp,
        effective: Some(PifConfig::parse_layered(&pif_text, &cfg_text)),
    }
}

/// Returns true if a running process with `nice_name` has a different effective spoof
/// configuration under `new` than under `old` and should be killed so the new config
/// applies on next start.
pub(crate) fn should_kill_process(
    nice_name: &str,
    old: Option<&PifConfig>,
    new: Option<&PifConfig>,
) -> bool {
    let old_target = old.and_then(|c| c.resolve_target(nice_name));
    let new_target = new.and_then(|c| c.resolve_target(nice_name));
    old_target != new_target
}

struct InotifyState {
    fd: OwnedFd,
    module_wd: Option<i32>,
    config_wd: Option<i32>,
    config_level: ConfigWatchLevel,
}

impl InotifyState {
    fn new(module_dir: &Path, config_dir: &Path) -> Option<Self> {
        let fd = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)
            .ok()?;
        let mut state = Self {
            fd,
            module_wd: None,
            config_wd: None,
            config_level: ConfigWatchLevel::None,
        };
        state.arm_module_watch(module_dir);
        state.rearm_config_watch(config_dir);
        Some(state)
    }

    fn arm_module_watch(&mut self, module_dir: &Path) {
        let flags = inotify::WatchFlags::CREATE
            | inotify::WatchFlags::DELETE
            | inotify::WatchFlags::CLOSE_WRITE
            | inotify::WatchFlags::MOVED_TO
            | inotify::WatchFlags::MOVED_FROM;
        if let Ok(wd) = inotify::add_watch(&self.fd, module_dir, flags) {
            self.module_wd = Some(wd);
        }
    }

    fn rearm_config_watch(&mut self, config_dir: &Path) {
        let parent_dir = config_dir.parent();
        let grandparent_dir = parent_dir.and_then(Path::parent);

        // Loop at most 3 steps so a rapid `mkdir -p` between `add_watch` and
        // child creation never leaves the watch stranded on a parent directory.
        for _ in 0..3 {
            let (desired_level, target_path, flags) = if config_dir.is_dir() {
                (
                    ConfigWatchLevel::ConfigDir,
                    config_dir,
                    inotify::WatchFlags::CREATE
                        | inotify::WatchFlags::DELETE
                        | inotify::WatchFlags::CLOSE_WRITE
                        | inotify::WatchFlags::MOVED_TO
                        | inotify::WatchFlags::MOVED_FROM
                        | inotify::WatchFlags::DELETE_SELF
                        | inotify::WatchFlags::MOVE_SELF,
                )
            } else if let Some(parent) = parent_dir
                && parent.is_dir()
            {
                (
                    ConfigWatchLevel::ParentDir,
                    parent,
                    inotify::WatchFlags::CREATE
                        | inotify::WatchFlags::MOVED_TO
                        | inotify::WatchFlags::DELETE_SELF
                        | inotify::WatchFlags::MOVE_SELF,
                )
            } else if let Some(gp) = grandparent_dir
                && gp.is_dir()
            {
                (
                    ConfigWatchLevel::GrandParentDir,
                    gp,
                    inotify::WatchFlags::CREATE | inotify::WatchFlags::MOVED_TO,
                )
            } else {
                return;
            };

            if self.config_level == desired_level && self.config_wd.is_some() {
                return;
            }

            if let Some(old_wd) = self.config_wd.take() {
                let _ = inotify::remove_watch(&self.fd, old_wd);
            }

            match inotify::add_watch(&self.fd, target_path, flags) {
                Ok(wd) => {
                    self.config_wd = Some(wd);
                    self.config_level = desired_level;
                    pif_info!(
                        "monitor: inotify armed on {} ({desired_level:?})",
                        target_path.display()
                    );
                }
                Err(_e) => {
                    self.config_level = ConfigWatchLevel::None;
                    pif_warn!(
                        "monitor: inotify add_watch({}) failed: {_e}",
                        target_path.display()
                    );
                    return;
                }
            }

            if desired_level == ConfigWatchLevel::ConfigDir {
                return;
            }
            // Re-check whether a deeper directory appeared before `add_watch` completed.
            let deeper_exists = match desired_level {
                ConfigWatchLevel::GrandParentDir => parent_dir.is_some_and(Path::is_dir),
                ConfigWatchLevel::ParentDir => config_dir.is_dir(),
                ConfigWatchLevel::ConfigDir | ConfigWatchLevel::None => false,
            };
            if !deeper_exists {
                return;
            }
        }
    }

    /// Drains all queued inotify events and classifies directory rearm, `module.prop` sync,
    /// and effective config change triggers.
    fn drain_events(&self, config_dir: &Path) -> DrainOutcome {
        let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.fd, &mut buf);

        let config_name = config_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("playintegrityfix");
        let parent_name = config_dir
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("modules_config");

        let pif_ready_flags = inotify::ReadFlags::CLOSE_WRITE
            | inotify::ReadFlags::MOVED_TO
            | inotify::ReadFlags::DELETE
            | inotify::ReadFlags::MOVED_FROM;
        let flag_file_flags = pif_ready_flags | inotify::ReadFlags::CREATE;

        let mut outcome = DrainOutcome::default();

        loop {
            match reader.next() {
                Ok(ev) => {
                    let wd = ev.wd();
                    let name = ev.file_name().and_then(|c| c.to_str().ok());
                    let flags = ev.events();

                    if Some(wd) == self.module_wd {
                        if name == Some("update") {
                            outcome.status_sync = true;
                        } else if name == Some("module.prop")
                            && flags.intersects(
                                inotify::ReadFlags::CLOSE_WRITE | inotify::ReadFlags::MOVED_TO,
                            )
                        {
                            // Root managers overwrite `module.prop` right after creating
                            // `update`; re-sync so the `[🔄 Module is updated...]` status
                            // is restored immediately (our own rename is a no-op via
                            // content equality check in `write_atomically_locked`).
                            outcome.prop_rewritten = true;
                        }
                    } else if Some(wd) == self.config_wd {
                        if flags.contains(inotify::ReadFlags::DELETE_SELF)
                            || flags.contains(inotify::ReadFlags::MOVE_SELF)
                            || flags.contains(inotify::ReadFlags::IGNORED)
                        {
                            outcome.rearm = true;
                            outcome.status_sync = true;
                            outcome.config_changed = true;
                        } else {
                            match self.config_level {
                                ConfigWatchLevel::ConfigDir => match name {
                                    Some(fname @ ("pif.prop" | "pif.config.prop")) => {
                                        // Ignore bare `CREATE` on regular files while a writer
                                        // still holds the fd open (0 bytes); act on `CLOSE_WRITE`,
                                        // atomic `MOVED_TO`, `DELETE`, `MOVED_FROM`, or symlinks.
                                        let is_symlink_create = flags
                                            .contains(inotify::ReadFlags::CREATE)
                                            && fs::symlink_metadata(config_dir.join(fname))
                                                .is_ok_and(|m| m.file_type().is_symlink());
                                        if flags.intersects(pif_ready_flags) || is_symlink_create {
                                            outcome.status_sync = true;
                                            outcome.config_changed = true;
                                        }
                                    }
                                    Some("script_only") if flags.intersects(flag_file_flags) => {
                                        outcome.status_sync = true;
                                        outcome.config_changed = true;
                                    }
                                    _ => {}
                                },
                                ConfigWatchLevel::ParentDir => {
                                    if name == Some(config_name) {
                                        outcome.rearm = true;
                                        outcome.status_sync = true;
                                        outcome.config_changed = true;
                                    }
                                }
                                ConfigWatchLevel::GrandParentDir => {
                                    if name == Some(parent_name) {
                                        outcome.rearm = true;
                                        outcome.status_sync = true;
                                        outcome.config_changed = true;
                                    }
                                }
                                ConfigWatchLevel::None => {}
                            }
                        }
                    }
                }
                Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => break,
                Err(_) => break,
            }
        }

        outcome
    }
}

impl ProcessMonitor {
    pub fn new(
        state_file: impl Into<PathBuf>,
        module_dir: impl Into<PathBuf>,
        config_dir: impl Into<PathBuf>,
        mod_prop: &'static ModuleProp,
    ) -> Self {
        Self {
            state_file: state_file.into(),
            module_dir: module_dir.into(),
            config_dir: config_dir.into(),
            mod_prop,
            last_failed: AtomicBool::new(false),
            started: AtomicBool::new(false),
            inner: Arc::new(MonitorInner {
                epoll: Mutex::new(None),
                poll_pids: Mutex::new(BTreeMap::new()),
                poll_cv: Condvar::new(),
                poll_thread_started: AtomicBool::new(false),
            }),
        }
    }

    /// Ensures the background `epoll` + `inotify` watcher thread is running.
    pub fn ensure_started(&'static self) -> bool {
        if self.started.load(Ordering::Acquire) {
            return true;
        }
        let mut guard = self.inner.epoll.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            self.started.store(true, Ordering::Release);
            return true;
        }

        let Ok(epfd) = epoll::create(epoll::CreateFlags::CLOEXEC) else {
            return false;
        };
        let Ok(wakefd) = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK) else {
            return false;
        };
        if epoll::add(&epfd, &wakefd, EventData::new_u64(WAKE_TOKEN), EventFlags::IN).is_err() {
            return false;
        }

        let inotify_state = InotifyState::new(&self.module_dir, &self.config_dir);
        if let Some(ref inot) = inotify_state
            && let Err(e) = epoll::add(
                &epfd,
                &inot.fd,
                EventData::new_u64(INOTIFY_TOKEN),
                EventFlags::IN,
            )
        {
            pif_warn!("monitor: failed to add inotify to epoll: {e}");
        }

        let init_snap = read_disk_config(&self.config_dir);
        self.seed_config_stamp(&init_snap.stamp, false);

        let raw_epfd = epfd.as_raw_fd();
        *guard = Some(EpollWatcher {
            epfd,
            wakefd,
            pidfds: BTreeMap::new(),
        });
        drop(guard);

        let spawned = std::thread::Builder::new()
            .name("pif-monitor".into())
            .spawn(move || self.epoll_loop(raw_epfd, inotify_state, init_snap.effective));
        if let Err(e) = spawned {
            pif_warn!("monitor: failed to spawn epoll thread: {e}");
            return false;
        }

        self.started.store(true, Ordering::Release);
        true
    }

    /// Resets live PID state on boot / `system_server` start and syncs `module.prop`.
    pub fn reset_on_boot(&'static self) -> bool {
        self.ensure_started();
        self.last_failed.store(false, Ordering::Release);
        {
            let mut ep_guard = self.inner.epoll.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(w) = ep_guard.as_mut() {
                for (_, pidfd) in std::mem::take(&mut w.pidfds) {
                    let _ = epoll::delete(&w.epfd, &pidfd);
                }
            }
        }
        {
            let mut poll_guard = self
                .inner
                .poll_pids
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            poll_guard.clear();
        }
        let boot_stamp = read_disk_config(&self.config_dir).stamp;
        let count = self.update_shared_state(|state| {
            state.pids.clear();
            state.stamp = Some(boot_stamp);
        });
        self.mod_prop.sync_status(ModuleStatus::Working(count))
    }

    /// Records a successful injection for `(pid, uid)`, arms exit monitoring, and immediately
    /// updates `module.prop` with the unique injected app count.
    pub fn register_injected(&'static self, pid: u32, uid: u32, _process_name: &str) {
        self.ensure_started();
        self.last_failed.store(false, Ordering::Release);
        let start_time = process_start_time(pid);

        match pidfd_open(pid) {
            Ok(pidfd) => {
                if self.arm_pidfd(pid, pidfd) {
                    pif_info!(
                        "monitor: armed pidfd watch for {_process_name} (pid={pid}, uid={uid})"
                    );
                } else {
                    self.arm_poll(pid, start_time);
                }
            }
            Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {
                pif_info!("monitor: {_process_name} (pid={pid}) already exited");
                self.refresh_status();
                return;
            }
            Err(_e) => {
                pif_info!("monitor: pidfd unavailable ({_e}), using 1s poll for pid={pid}");
                self.arm_poll(pid, start_time);
            }
        }

        let app_count = self.update_shared_pids(|map| {
            map.insert(pid, TrackedProcess { uid, start_time });
        });
        pif_info!(
            "monitor: registered {_process_name} (pid={pid}, uid={uid}), active_apps={app_count}"
        );
        self.mod_prop.sync_status(ModuleStatus::Working(app_count));
    }

    /// Marks an injection failure and updates `module.prop`.
    pub fn report_failure(&'static self) {
        self.last_failed.store(true, Ordering::Release);
        self.mod_prop.sync_status(ModuleStatus::InjectFailure);
    }

    /// Re-prunes shared active PIDs and syncs `module.prop` without changing tracked entries.
    pub fn refresh_status(&'static self) {
        let count = self.update_shared_pids(|_| {});
        let status = if self.last_failed.load(Ordering::Acquire) && count == 0 {
            ModuleStatus::InjectFailure
        } else {
            ModuleStatus::Working(count)
        };
        self.mod_prop.sync_status(status);
    }

    fn on_process_exited(&'static self, pid: u32) {
        let app_count = self.update_shared_pids(|map| {
            map.remove(&pid);
        });
        pif_info!("monitor: pid={pid} exited, active_apps={app_count}");
        let status = if self.last_failed.load(Ordering::Acquire) && app_count == 0 {
            ModuleStatus::InjectFailure
        } else {
            ModuleStatus::Working(app_count)
        };
        self.mod_prop.sync_status(status);
    }

    fn arm_pidfd(&'static self, pid: u32, pidfd: OwnedFd) -> bool {
        if !self.ensure_started() {
            return false;
        }
        let mut guard = self.inner.epoll.lock().unwrap_or_else(|e| e.into_inner());
        let Some(watcher) = guard.as_mut() else {
            return false;
        };

        if let Some(old) = watcher.pidfds.remove(&pid) {
            let _ = epoll::delete(&watcher.epfd, &old);
        }

        if epoll::add(
            &watcher.epfd,
            &pidfd,
            EventData::new_u64(pid as u64),
            EventFlags::IN,
        )
        .is_err()
        {
            return false;
        }
        watcher.pidfds.insert(pid, pidfd);
        let _ = rustix::io::write(&watcher.wakefd, &1u64.to_ne_bytes());
        true
    }

    fn epoll_loop(
        &'static self,
        raw_epfd: i32,
        mut inotify_state: Option<InotifyState>,
        mut last_effective: Option<PifConfig>,
    ) {
        // `epfd` lives inside `self.inner.epoll` for the lifetime of the static companion.
        let epfd = unsafe { BorrowedFd::borrow_raw(raw_epfd) };
        let mut events = [MaybeUninit::<epoll::Event>::uninit(); 16];

        loop {
            let ready = match epoll::wait(epfd, &mut events, None) {
                Ok((ready, _)) => ready,
                Err(e) if e == rustix::io::Errno::INTR => continue,
                Err(e) => {
                    pif_warn!("monitor: epoll_wait failed: {e}");
                    return;
                }
            };

            let mut exited_pids = Vec::new();
            let mut inotify_triggered = false;

            for ev in ready {
                let token = ev.data.u64();
                if token == WAKE_TOKEN {
                    let guard = self.inner.epoll.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(w) = guard.as_ref() {
                        let mut drain = [0u8; 8];
                        let _ = rustix::io::read(&w.wakefd, &mut drain);
                    }
                } else if token == INOTIFY_TOKEN {
                    inotify_triggered = true;
                } else {
                    exited_pids.push(token as u32);
                }
            }

            if inotify_triggered && let Some(ref mut inot) = inotify_state {
                let outcome = inot.drain_events(&self.config_dir);
                if outcome.rearm {
                    // Handle rapid `mkdir -p /data/adb/modules_config/playintegrityfix` by
                    // stepping directly to the deepest currently-existing directory.
                    inot.config_level = ConfigWatchLevel::None;
                    inot.rearm_config_watch(&self.config_dir);
                }
                if outcome.config_changed {
                    let new_snap = read_disk_config(&self.config_dir);
                    if new_snap.effective != last_effective {
                        let old_effective =
                            std::mem::replace(&mut last_effective, new_snap.effective);
                        if self.claim_config_stamp(&new_snap.stamp) {
                            self.kill_affected_processes(
                                old_effective.as_ref(),
                                last_effective.as_ref(),
                            );
                        }
                    }
                }
                if outcome.status_sync {
                    pif_info!("monitor: inotify event detected, syncing module.prop");
                    self.refresh_status();
                } else if outcome.prop_rewritten {
                    self.refresh_status();
                }
            }

            if !exited_pids.is_empty() {
                {
                    let mut guard = self.inner.epoll.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(w) = guard.as_mut() {
                        for &pid in &exited_pids {
                            if let Some(pidfd) = w.pidfds.remove(&pid) {
                                let _ = epoll::delete(&w.epfd, &pidfd);
                            }
                        }
                    }
                }
                for pid in exited_pids {
                    self.on_process_exited(pid);
                }
            }
        }
    }

    fn kill_affected_processes(&self, old: Option<&PifConfig>, new: Option<&PifConfig>) {
        let mut killed = BTreeSet::new();

        for (pid, name) in list_running_app_processes() {
            if !should_kill_process(&name, old, new) {
                continue;
            }
            match kill_process_sigkill(pid) {
                Ok(()) => {
                    killed.insert(pid);
                    pif_info!("monitor: killed {name} (pid={pid}) due to config change");
                }
                Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {}
                Err(e) => {
                    pif_warn!("monitor: failed to kill {name} (pid={pid}): {e}");
                }
            }
        }

        // Belt-and-suspenders: if injection was disabled (`script_only` or missing config),
        // also kill any remaining live tracked PIDs from `.active_pids`.
        if new.is_none() {
            let tracked = self.snapshot_shared_pids();
            for (pid, st) in tracked {
                if killed.contains(&pid) || !process_alive(pid, st) {
                    continue;
                }
                match kill_process_sigkill(pid) {
                    Ok(()) => {
                        killed.insert(pid);
                        pif_info!("monitor: killed tracked pid={pid} due to config disable");
                    }
                    Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {}
                    Err(e) => {
                        pif_warn!("monitor: failed to kill tracked pid={pid}: {e}");
                    }
                }
            }
        }
    }

    fn arm_poll(&'static self, pid: u32, start_time: Option<u64>) {
        {
            let mut guard = self
                .inner
                .poll_pids
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard.insert(pid, start_time);
        }
        self.inner.poll_cv.notify_one();

        if !self.inner.poll_thread_started.swap(true, Ordering::AcqRel) {
            let _ = std::thread::Builder::new()
                .name("pif-poll-watch".into())
                .spawn(move || self.poll_loop());
        }
    }

    fn poll_loop(&'static self) {
        loop {
            let snapshot: Vec<(u32, Option<u64>)> = {
                let mut guard = self
                    .inner
                    .poll_pids
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                while guard.is_empty() {
                    guard = self
                        .inner
                        .poll_cv
                        .wait(guard)
                        .unwrap_or_else(|e| e.into_inner());
                }
                guard.iter().map(|(&p, &st)| (p, st)).collect()
            };

            std::thread::sleep(POLL_INTERVAL);

            let mut dead = Vec::new();
            for (pid, st) in snapshot {
                if !process_alive(pid, st) {
                    dead.push(pid);
                }
            }

            if !dead.is_empty() {
                {
                    let mut guard = self
                        .inner
                        .poll_pids
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    for &pid in &dead {
                        guard.remove(&pid);
                    }
                }
                for pid in dead {
                    self.on_process_exited(pid);
                }
            }
        }
    }

    /// Reads, prunes dead entries, mutates, and persists the shared `flock`-locked
    /// `.active_pids` registry, returning the exact live unique app (UID) count across all ABIs.
    fn update_shared_pids(&self, mutate: impl FnOnce(&mut BTreeMap<u32, TrackedProcess>)) -> usize {
        self.update_shared_state(|state| mutate(&mut state.pids))
    }

    fn update_shared_state(&self, mutate: impl FnOnce(&mut SharedState)) -> usize {
        let Ok(mut file) = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&self.state_file)
        else {
            return 0;
        };

        let raw_fd = file.as_raw_fd();
        if flock_exclusive(raw_fd).is_err() {
            return 0;
        }

        let original = read_shared_state(&mut file);
        let mut state = original.clone();
        state
            .pids
            .retain(|&pid, info| process_alive(pid, info.start_time));
        mutate(&mut state);
        if state != original {
            let _ = write_shared_state(&mut file, &state);
        }
        let app_count = active_app_count(&state.pids);

        flock_unlock(raw_fd);
        app_count
    }

    fn seed_config_stamp(&self, stamp: &str, overwrite: bool) {
        self.update_shared_state(|state| {
            if overwrite || state.stamp.is_none() {
                state.stamp = Some(stamp.to_string());
            }
        });
    }

    /// Atomically claims `stamp` under the shared `.active_pids` lock so only one ABI
    /// companion executes the kill sweep for a given config change.
    fn claim_config_stamp(&self, stamp: &str) -> bool {
        let mut claimed = false;
        self.update_shared_state(|state| {
            if state.stamp.as_deref() != Some(stamp) {
                state.stamp = Some(stamp.to_string());
                claimed = true;
            }
        });
        claimed
    }

    fn snapshot_shared_pids(&self) -> Vec<(u32, Option<u64>)> {
        let mut out = Vec::new();
        self.update_shared_state(|state| {
            out = state
                .pids
                .iter()
                .map(|(&p, info)| (p, info.start_time))
                .collect();
        });
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TrackedProcess {
    uid: u32,
    start_time: Option<u64>,
}

#[derive(Clone, Default, PartialEq, Eq)]
struct SharedState {
    stamp: Option<String>,
    pids: BTreeMap<u32, TrackedProcess>,
}

fn active_app_count(pids: &BTreeMap<u32, TrackedProcess>) -> usize {
    pids.values()
        .map(|info| info.uid)
        .collect::<BTreeSet<u32>>()
        .len()
}

fn read_shared_state(file: &mut File) -> SharedState {
    let mut text = String::new();
    let _ = file.seek(SeekFrom::Start(0));
    let _ = file.read_to_string(&mut text);

    let mut state = SharedState::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("#stamp ") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                state.stamp = Some(trimmed.to_string());
            }
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(pid_s) = parts.next() else { continue };
        let Ok(pid) = pid_s.parse::<u32>() else {
            continue;
        };
        let Some(uid_s) = parts.next() else { continue };
        let Ok(uid) = uid_s.parse::<u32>() else {
            continue;
        };
        let start_time = parts.next().and_then(|s| s.parse::<u64>().ok());
        state.pids.insert(pid, TrackedProcess { uid, start_time });
    }
    state
}

fn write_shared_state(file: &mut File, state: &SharedState) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.set_len(0)?;
    if let Some(ref stamp) = state.stamp {
        writeln!(file, "#stamp {stamp}")?;
    }
    for (&pid, info) in &state.pids {
        match info.start_time {
            Some(ts) => writeln!(file, "{pid} {} {ts}", info.uid)?,
            None => writeln!(file, "{pid} {}", info.uid)?,
        }
    }
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inotify_steps_down_from_grandparent_and_detects_config_changes() {
        let base = std::env::temp_dir().join(format!(
            "pif_inotify_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mod_dir = base.join("module");
        let data_dir = base.join("data");
        let cfg_parent = data_dir.join("modules_config");
        let cfg_dir = cfg_parent.join("playintegrityfix");

        fs::create_dir_all(&mod_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();

        let mut inot = InotifyState::new(&mod_dir, &cfg_dir).unwrap();
        assert_eq!(inot.config_level, ConfigWatchLevel::GrandParentDir);

        // Creating parent + config dir triggers rearm, status sync, and config check.
        fs::create_dir_all(&cfg_dir).unwrap();
        let out = inot.drain_events(&cfg_dir);
        assert!(out.rearm);
        assert!(out.status_sync);
        assert!(out.config_changed);

        inot.config_level = ConfigWatchLevel::None;
        inot.rearm_config_watch(&cfg_dir);
        assert_eq!(inot.config_level, ConfigWatchLevel::ConfigDir);

        // Writing and closing pif.prop triggers config_changed without rearm.
        fs::write(cfg_dir.join("pif.prop"), "MODEL=Pixel 9\n").unwrap();
        let out = inot.drain_events(&cfg_dir);
        assert!(!out.rearm);
        assert!(out.status_sync);
        assert!(out.config_changed);

        // Writing and closing pif.config.prop also triggers config_changed without rearm.
        fs::write(
            cfg_dir.join("pif.config.prop"),
            "com.android.vending.BUILD=true\n",
        )
        .unwrap();
        let out = inot.drain_events(&cfg_dir);
        assert!(!out.rearm);
        assert!(out.status_sync);
        assert!(out.config_changed);

        // Creating module update flag only syncs status, does NOT trigger process kills.
        fs::write(mod_dir.join("update"), "").unwrap();
        let out = inot.drain_events(&cfg_dir);
        assert!(!out.rearm);
        assert!(out.status_sync);
        assert!(!out.config_changed);

        // Removing the config directory steps back up to ParentDir.
        fs::remove_dir_all(&cfg_dir).unwrap();
        let out = inot.drain_events(&cfg_dir);
        assert!(out.rearm);
        assert!(out.status_sync);
        assert!(out.config_changed);

        inot.config_level = ConfigWatchLevel::None;
        inot.rearm_config_watch(&cfg_dir);
        assert_eq!(inot.config_level, ConfigWatchLevel::ParentDir);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn config_diff_kills_only_affected_targets() {
        let base_cfg = PifConfig::parse(
            r#"
FINGERPRINT=google/panther_beta/panther:16/BP22/111:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2025-04-05
DEVICE_INITIAL_SDK_INT=33

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=true
com.android.vending.BUILD=true
com.android.vending.PROP=true
com.example.provideronly.PROVIDER=true
"#,
        );

        // 1. None -> Some: kills all newly scoped targets, leaves unscoped alone.
        assert!(should_kill_process(
            "com.google.android.gms.unstable",
            None,
            Some(&base_cfg)
        ));
        assert!(should_kill_process(
            "com.android.vending:background",
            None,
            Some(&base_cfg)
        ));
        assert!(!should_kill_process(
            "com.example.unscoped",
            None,
            Some(&base_cfg)
        ));

        // 2. Some -> None (script_only / deleted): kills all previously scoped targets.
        assert!(should_kill_process(
            "com.google.android.gms.unstable",
            Some(&base_cfg),
            None
        ));
        assert!(!should_kill_process(
            "com.example.unscoped",
            Some(&base_cfg),
            None
        ));

        // 3. Per-app edit on vending: kills vending*, leaves gms.unstable untouched.
        let vending_edited = PifConfig::parse(
            r#"
FINGERPRINT=google/panther_beta/panther:16/BP22/111:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2025-04-05
DEVICE_INITIAL_SDK_INT=33

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=true
com.android.vending.BUILD=true
com.android.vending.BUILD.MODEL=Pixel 6
com.android.vending.PROP=true
com.example.provideronly.PROVIDER=true
"#,
        );
        assert!(should_kill_process(
            "com.android.vending",
            Some(&base_cfg),
            Some(&vending_edited)
        ));
        assert!(should_kill_process(
            "com.android.vending:background",
            Some(&base_cfg),
            Some(&vending_edited)
        ));
        assert!(!should_kill_process(
            "com.google.android.gms.unstable",
            Some(&base_cfg),
            Some(&vending_edited)
        ));

        // 4. Global MODEL change: kills BUILD/PROP targets, leaves provider-only untouched.
        let global_edited = PifConfig::parse(
            r#"
FINGERPRINT=google/panther_beta/panther:16/BP22/111:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 9
SECURITY_PATCH=2025-04-05
DEVICE_INITIAL_SDK_INT=33

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=true
com.android.vending.BUILD=true
com.android.vending.PROP=true
com.example.provideronly.PROVIDER=true
"#,
        );
        assert!(should_kill_process(
            "com.google.android.gms.unstable",
            Some(&base_cfg),
            Some(&global_edited)
        ));
        assert!(should_kill_process(
            "com.android.vending",
            Some(&base_cfg),
            Some(&global_edited)
        ));
        assert!(!should_kill_process(
            "com.example.provideronly",
            Some(&base_cfg),
            Some(&global_edited)
        ));

        // 5. Adding a new target kills only that target.
        let added_target = PifConfig::parse(
            r#"
FINGERPRINT=google/panther_beta/panther:16/BP22/111:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2025-04-05
DEVICE_INITIAL_SDK_INT=33

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=true
com.android.vending.BUILD=true
com.android.vending.PROP=true
com.example.provideronly.PROVIDER=true
io.github.vvb2060.keyattestation.BUILD=true
"#,
        );
        assert!(should_kill_process(
            "io.github.vvb2060.keyattestation",
            Some(&base_cfg),
            Some(&added_target)
        ));
        assert!(!should_kill_process(
            "com.android.vending",
            Some(&base_cfg),
            Some(&added_target)
        ));

        // 6. Global PROP change: kills PROP=true targets, leaves provider-only untouched.
        let global_prop_edited = PifConfig::parse(
            r#"
FINGERPRINT=google/panther_beta/panther:16/BP22/111:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2025-04-05
DEVICE_INITIAL_SDK_INT=33

PROP.ro.boot.verifiedbootstate=green

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=true
com.android.vending.BUILD=true
com.android.vending.PROP=true
com.example.provideronly.PROVIDER=true
"#,
        );
        assert!(should_kill_process(
            "com.google.android.gms.unstable",
            Some(&base_cfg),
            Some(&global_prop_edited)
        ));
        assert!(should_kill_process(
            "com.android.vending",
            Some(&base_cfg),
            Some(&global_prop_edited)
        ));
        assert!(!should_kill_process(
            "com.example.provideronly",
            Some(&base_cfg),
            Some(&global_prop_edited)
        ));

        // 7. Comment/whitespace-only change kills nothing.
        let comment_only = PifConfig::parse(
            r#"
# just a comment
FINGERPRINT=google/panther_beta/panther:16/BP22/111:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2025-04-05
DEVICE_INITIAL_SDK_INT=33

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=true
com.android.vending.BUILD=true
com.android.vending.PROP=true
com.example.provideronly.PROVIDER=true
"#,
        );
        assert!(!should_kill_process(
            "com.google.android.gms.unstable",
            Some(&base_cfg),
            Some(&comment_only)
        ));
        assert!(!should_kill_process(
            "com.android.vending",
            Some(&base_cfg),
            Some(&comment_only)
        ));
    }

    #[test]
    fn active_app_count_groups_subprocesses_by_uid() {
        let mut pids = BTreeMap::new();
        // Play Store main + :background + :quick_launch share UID 10097
        pids.insert(
            2401,
            TrackedProcess {
                uid: 10097,
                start_time: Some(100),
            },
        );
        pids.insert(
            2553,
            TrackedProcess {
                uid: 10097,
                start_time: Some(105),
            },
        );
        pids.insert(
            2637,
            TrackedProcess {
                uid: 10097,
                start_time: Some(110),
            },
        );
        // DroidGuard on UID 10094
        pids.insert(
            2931,
            TrackedProcess {
                uid: 10094,
                start_time: Some(120),
            },
        );

        assert_eq!(active_app_count(&pids), 2);

        // One vending subprocess exits -> UID 10097 still active -> still 2 apps
        pids.remove(&2553);
        assert_eq!(active_app_count(&pids), 2);

        // Remaining vending processes exit -> drops to 1 app
        pids.remove(&2401);
        pids.remove(&2637);
        assert_eq!(active_app_count(&pids), 1);

        // DroidGuard exits -> 0 apps
        pids.remove(&2931);
        assert_eq!(active_app_count(&pids), 0);
    }

    #[test]
    fn inotify_detects_module_prop_overwrite_after_update_flag() {
        let base = std::env::temp_dir().join(format!("pif_modprop_ovw_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mod_dir = base.join("mod");
        let cfg_dir = base.join("cfg");
        fs::create_dir_all(&mod_dir).unwrap();
        fs::create_dir_all(&cfg_dir).unwrap();

        let inot = InotifyState::new(&mod_dir, &cfg_dir).expect("inotify init");
        let mp = ModuleProp::new(
            &mod_dir,
            cfg_dir.join("script_only"),
            cfg_dir.join("pif.prop"),
            cfg_dir.join("pif.config.prop"),
        );

        // 1. Root manager creates `update` flag -> status_sync triggers Updated write
        fs::write(mod_dir.join("update"), "").unwrap();
        let o1 = inot.drain_events(&cfg_dir);
        assert!(o1.status_sync);
        assert!(mp.sync_status(ModuleStatus::Working(0)));
        assert!(fs::read_to_string(mod_dir.join("module.prop"))
            .unwrap()
            .contains("Module is updated"));

        // Drain our own rename MOVED_TO echo (prop_rewritten=true, sync is a no-op)
        let echo = inot.drain_events(&cfg_dir);
        assert!(echo.prop_rewritten);
        assert!(mp.sync_status(ModuleStatus::Working(0)));
        // No second event emitted since content was unchanged
        let quiet = inot.drain_events(&cfg_dir);
        assert!(!quiet.prop_rewritten && !quiet.status_sync);

        // 2. Root manager copies fresh module.prop over module_dir/module.prop
        fs::write(mod_dir.join("module.prop"), "id=playintegrityfix\ndescription=fresh\n")
            .unwrap();
        let o2 = inot.drain_events(&cfg_dir);
        assert!(o2.prop_rewritten);
        assert!(mp.sync_status(ModuleStatus::Working(0)));
        assert!(fs::read_to_string(mod_dir.join("module.prop"))
            .unwrap()
            .contains("Module is updated"));

        let _ = fs::remove_dir_all(&base);
    }
}
