// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

use std::{collections::BTreeMap, env, fs, path::PathBuf, process::Command};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let module_prop = manifest_dir.join("../module/module.prop");
    let exports_map = manifest_dir.join("exports.map");

    println!("cargo:rerun-if-changed={}", module_prop.display());
    println!("cargo:rerun-if-changed={}", exports_map.display());
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-env-changed=PIF_VERSION");
    println!("cargo:rerun-if-env-changed=PIF_VERSION_CODE");

    emit_module_prop_meta(&module_prop);
    emit_git_ident();

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    if target_os == "android" {
        println!("cargo:rustc-link-lib=log");
        println!(
            "cargo:rustc-cdylib-link-arg=-Wl,--version-script={}",
            exports_map.display()
        );
        println!("cargo:rustc-cdylib-link-arg=-Wl,--gc-sections");
        if target_arch == "aarch64" || target_arch == "x86_64" {
            // Flexible 16 KiB page-size support for Android 15+ devices.
            println!("cargo:rustc-cdylib-link-arg=-Wl,-z,max-page-size=16384");
        }
    }
}

fn emit_module_prop_meta(path: &PathBuf) {
    let content = fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let mut props = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            props.insert(k.trim().to_string(), v.trim().to_string());
        }
    }

    let require = |key: &str| -> String {
        props
            .get(key)
            .cloned()
            .unwrap_or_else(|| panic!("'{key}' not found in {}", path.display()))
    };

    let version = env::var("PIF_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            let raw = require("version");
            if raw.contains("{VERSION}") {
                git_output(&["describe", "--tags", "--abbrev=0"])
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "unknown".into())
            } else {
                raw
            }
        });

    let version_code = env::var("PIF_VERSION_CODE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            let raw = require("versionCode");
            if raw.contains("{VERSIONCODE}") {
                let commits = git_output(&["rev-list", "--count", "HEAD"])
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                (50_000 + commits).to_string()
            } else {
                raw
            }
        });

    println!("cargo:rustc-env=PIF_MOD_ID={}", require("id"));
    println!("cargo:rustc-env=PIF_MOD_NAME={}", require("name"));
    println!("cargo:rustc-env=PIF_MOD_VERSION={version}");
    println!("cargo:rustc-env=PIF_MOD_VERSION_CODE={version_code}");
    println!("cargo:rustc-env=PIF_MOD_AUTHOR={}", require("author"));
    println!(
        "cargo:rustc-env=PIF_MOD_DESCRIPTION={}",
        require("description")
    );
    println!(
        "cargo:rustc-env=PIF_MOD_UPDATE_JSON={}",
        props.get("updateJson").cloned().unwrap_or_default()
    );
}

fn emit_git_ident() {
    let hash = git_output(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git_output(&["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|s| !s.is_empty());
    let ident = if dirty { format!("{hash}-dirty") } else { hash };
    println!("cargo:rustc-env=PIF_GIT_HASH={ident}");
}

fn git_output(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
