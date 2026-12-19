// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 KOWX712

//! Atomic dynamic `module.prop` status writer.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::{pif_error, pif_info};

const MOD_ID: &str = env!("PIF_MOD_ID");
const MOD_NAME: &str = env!("PIF_MOD_NAME");
const MOD_VERSION: &str = env!("PIF_MOD_VERSION");
const MOD_VERSION_CODE: &str = env!("PIF_MOD_VERSION_CODE");
const MOD_AUTHOR: &str = env!("PIF_MOD_AUTHOR");
const MOD_DEFAULT_DESC: &str = env!("PIF_MOD_DESCRIPTION");
const MOD_UPDATE_JSON: &str = env!("PIF_MOD_UPDATE_JSON");

const PREFIX_SCRIPT_ONLY: &str = "[⏹ Script-only mode enabled, not injecting] ";
const PREFIX_NO_CONFIG: &str = "[⚠️ Config not found] ";
const PREFIX_FAILURE: &str = "[❌ Injection failed, check logs for details] ";
const PREFIX_UPDATED: &str = "[🔄 Module is updated, reboot to take effect] ";
const PREFIX_WORKING_NONE: &str = "[✅ Working, no target app is running] ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WriteOutcome {
    Unchanged,
    Updated,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleStatus {
    Updated,
    ScriptOnly,
    NoConfig,
    InjectFailure,
    Working(usize),
}

pub struct ModuleProp {
    module_dir: PathBuf,
    prop_path: PathBuf,
    update_flag_path: PathBuf,
    script_only_flag_path: PathBuf,
    pif_prop_path: PathBuf,
    user_config_path: PathBuf,
    lock: Mutex<()>,
    last_status: Mutex<Option<ModuleStatus>>,
}

impl ModuleProp {
    pub fn new(
        module_dir: impl Into<PathBuf>,
        script_only_flag: impl Into<PathBuf>,
        pif_prop_path: impl Into<PathBuf>,
        user_config_path: impl Into<PathBuf>,
    ) -> Self {
        let module_dir = module_dir.into();
        let prop_path = module_dir.join("module.prop");
        let update_flag_path = module_dir.join("update");
        Self {
            module_dir,
            prop_path,
            update_flag_path,
            script_only_flag_path: script_only_flag.into(),
            pif_prop_path: pif_prop_path.into(),
            user_config_path: user_config_path.into(),
            lock: Mutex::new(()),
            last_status: Mutex::new(None),
        }
    }

    /// Returns true if the last written status was unset or non-active (`NoConfig`,
    /// `ScriptOnly`, or `Updated`), meaning `module.prop` should be resynced once config
    /// becomes valid.
    pub fn needs_working_sync(&self) -> bool {
        let guard = self.last_status.lock().unwrap_or_else(|e| e.into_inner());
        match *guard {
            None | Some(ModuleStatus::NoConfig | ModuleStatus::ScriptOnly) => true,
            Some(ModuleStatus::Updated) => !self.has_update_flag(),
            Some(ModuleStatus::InjectFailure | ModuleStatus::Working(_)) => false,
        }
    }

    pub fn has_update_flag(&self) -> bool {
        self.update_flag_path.exists()
    }

    pub fn is_script_only(&self) -> bool {
        self.script_only_flag_path.exists()
    }

    pub fn has_config(&self) -> bool {
        self.pif_prop_path.is_file() && self.user_config_path.is_file()
    }

    /// Resolves effective status respecting precedence:
    /// `Updated` > `ScriptOnly` > `NoConfig` > caller-supplied runtime status.
    pub fn effective_status(&self, runtime_status: ModuleStatus) -> ModuleStatus {
        if self.has_update_flag() {
            ModuleStatus::Updated
        } else if self.is_script_only() {
            ModuleStatus::ScriptOnly
        } else if !self.has_config() {
            ModuleStatus::NoConfig
        } else {
            runtime_status
        }
    }

    pub fn sync_status(&self, runtime_status: ModuleStatus) -> bool {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let effective = self.effective_status(runtime_status);
        let content = build_content(effective);
        match self.write_atomically_locked(&content) {
            WriteOutcome::Updated => {
                let mut last = self.last_status.lock().unwrap_or_else(|e| e.into_inner());
                *last = Some(effective);
                pif_info!("module.prop synced: {:?}", effective);
                true
            }
            WriteOutcome::Unchanged => {
                let mut last = self.last_status.lock().unwrap_or_else(|e| e.into_inner());
                *last = Some(effective);
                true
            }
            WriteOutcome::Failed => false,
        }
    }

    fn write_atomically_locked(&self, content: &str) -> WriteOutcome {
        if let Ok(existing) = fs::read_to_string(&self.prop_path)
            && existing == content
        {
            return WriteOutcome::Unchanged;
        }

        let pid = std::process::id();
        let tid = unsafe { libc::syscall(libc::SYS_gettid) };
        let tmp_path = self.module_dir.join(format!(".module.prop.{pid}.{tid}.tmp"));

        let write_result = (|| -> std::io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
                .mode(0o644)
                .open(&tmp_path)?;
            let _ = file.set_permissions(fs::Permissions::from_mode(0o644));
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &self.prop_path)?;
            sync_dir(&self.module_dir);
            Ok(())
        })();

        if let Err(e) = write_result {
            pif_error!(
                "[MOD-PROP] atomic update of {} failed: {e}",
                self.prop_path.display()
            );
            let _ = fs::remove_file(&tmp_path);
            return WriteOutcome::Failed;
        }
        WriteOutcome::Updated
    }
}

fn sync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

pub fn description_for(status: ModuleStatus) -> String {
    match status {
        ModuleStatus::Updated => format!("{PREFIX_UPDATED}{MOD_DEFAULT_DESC}"),
        ModuleStatus::ScriptOnly => format!("{PREFIX_SCRIPT_ONLY}{MOD_DEFAULT_DESC}"),
        ModuleStatus::NoConfig => format!("{PREFIX_NO_CONFIG}{MOD_DEFAULT_DESC}"),
        ModuleStatus::InjectFailure => format!("{PREFIX_FAILURE}{MOD_DEFAULT_DESC}"),
        ModuleStatus::Working(0) => format!("{PREFIX_WORKING_NONE}{MOD_DEFAULT_DESC}"),
        ModuleStatus::Working(1) => format!("[✅ Working, injected into 1 app] {MOD_DEFAULT_DESC}"),
        ModuleStatus::Working(n) => {
            format!("[✅ Working, injected into {n} apps] {MOD_DEFAULT_DESC}")
        }
    }
}

pub fn build_content(status: ModuleStatus) -> String {
    let mut out = String::with_capacity(256);
    out.push_str("id=");
    out.push_str(MOD_ID);
    out.push_str("\nname=");
    out.push_str(MOD_NAME);
    out.push_str("\nversion=");
    out.push_str(MOD_VERSION);
    out.push_str("\nversionCode=");
    out.push_str(MOD_VERSION_CODE);
    out.push_str("\nauthor=");
    out.push_str(MOD_AUTHOR);
    out.push_str("\ndescription=");
    out.push_str(&description_for(status));
    out.push('\n');
    if !MOD_UPDATE_JSON.is_empty() {
        out.push_str("updateJson=");
        out.push_str(MOD_UPDATE_JSON);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_working_and_error_descriptions() {
        assert!(description_for(ModuleStatus::Working(0))
            .starts_with("[✅ Working, no target app is running] "));
        assert!(description_for(ModuleStatus::Working(1))
            .starts_with("[✅ Working, injected into 1 app] "));
        assert!(description_for(ModuleStatus::Working(2))
            .starts_with("[✅ Working, injected into 2 apps] "));
        assert!(description_for(ModuleStatus::NoConfig).starts_with("[⚠️ Config not found] "));
    }

    #[test]
    fn atomic_write_respects_precedence() {
        let dir = std::env::temp_dir().join(format!("pif_modprop_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let script_flag = dir.join("script_only");
        let pif_file = dir.join("pif.prop");
        let user_cfg_file = dir.join("pif.config.prop");

        let mp = ModuleProp::new(&dir, &script_flag, &pif_file, &user_cfg_file);
        assert!(mp.needs_working_sync());
        // Neither config file exists yet
        assert!(mp.sync_status(ModuleStatus::Working(0)));
        assert!(mp.needs_working_sync());
        assert!(fs::read_to_string(dir.join("module.prop"))
            .unwrap()
            .contains("Config not found"));

        // Only pif.prop exists -> still Config not found (both files required)
        fs::write(&pif_file, "MODEL=Pixel 7\n").unwrap();
        assert!(mp.sync_status(ModuleStatus::Working(0)));
        assert!(fs::read_to_string(dir.join("module.prop"))
            .unwrap()
            .contains("Config not found"));

        // Both pif.prop and pif.config.prop exist -> Working(2)
        fs::write(&user_cfg_file, "com.android.vending.BUILD=true\n").unwrap();
        assert!(mp.sync_status(ModuleStatus::Working(2)));
        assert!(!mp.needs_working_sync());
        assert!(fs::read_to_string(dir.join("module.prop"))
            .unwrap()
            .contains("injected into 2 apps"));

        // Script-only overrides Working
        fs::write(&script_flag, "").unwrap();
        assert!(mp.sync_status(ModuleStatus::Working(2)));
        assert!(mp.needs_working_sync());
        assert!(fs::read_to_string(dir.join("module.prop"))
            .unwrap()
            .contains("Script-only mode"));

        let _ = fs::remove_dir_all(&dir);
    }
}
