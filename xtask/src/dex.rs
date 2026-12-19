// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

use std::{fs, path::Path, process::Command};

use anyhow::{Context, Result, bail};

pub fn build_dex(root: &Path, sdk_dir: &Path, out_dex: &Path, verbose: bool) -> Result<()> {
    let gradlew = if cfg!(windows) {
        root.join("gradlew.bat")
    } else {
        root.join("gradlew")
    };
    if !gradlew.is_file() {
        bail!("Gradle wrapper not found at {}", gradlew.display());
    }

    println!("==> Building classes.dex via Gradle (:dex:minifyReleaseWithR8)");
    let mut cmd = Command::new(&gradlew);
    cmd.current_dir(root)
        .env("ANDROID_HOME", sdk_dir)
        .env("ANDROID_SDK_ROOT", sdk_dir)
        .arg(":dex:minifyReleaseWithR8");
    if verbose {
        cmd.arg("--info");
    }

    let status = cmd
        .status()
        .with_context(|| format!("failed to spawn {}", gradlew.display()))?;
    if !status.success() {
        bail!("gradle :dex:minifyReleaseWithR8 failed ({status})");
    }

    let produced = root.join("dex/build/intermediates/dex/release/minifyReleaseWithR8/classes.dex");
    if !produced.is_file() {
        bail!(
            "Gradle did not produce expected DEX at {}",
            produced.display()
        );
    }

    if let Some(parent) = out_dex.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(&produced, out_dex)
        .with_context(|| format!("failed to copy {} -> {}", produced.display(), out_dex.display()))?;

    let size_kib = fs::metadata(out_dex)?.len() as f64 / 1024.0;
    println!("  [ok] classes.dex ({size_kib:.1} KiB, R8 minified)");
    Ok(())
}
