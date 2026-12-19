// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

/// Recursively packs `src_dir` into `zip_path` in deterministic sorted order.
pub fn zip_directory(src_dir: &Path, zip_path: &Path) -> Result<()> {
    if let Some(parent) = zip_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let file = File::create(zip_path)
        .with_context(|| format!("failed to create {}", zip_path.display()))?;
    let mut writer = ZipWriter::new(file);

    let mut entries = Vec::new();
    collect_entries(src_dir, &mut entries)?;
    entries.sort();

    let mut buf = Vec::new();
    for abs_path in entries {
        let rel = abs_path
            .strip_prefix(src_dir)
            .with_context(|| format!("strip_prefix failed for {}", abs_path.display()))?;
        let rel_str = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");

        let meta = fs::metadata(&abs_path)?;
        if meta.is_dir() {
            let opts = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Stored)
                .unix_permissions(0o755);
            writer.add_directory(format!("{rel_str}/"), opts)?;
        } else if meta.is_file() {
            let mode = file_mode(&abs_path, &meta);
            let opts = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(9))
                .unix_permissions(mode);
            writer.start_file(&rel_str, opts)?;
            buf.clear();
            File::open(&abs_path)?.read_to_end(&mut buf)?;
            writer.write_all(&buf)?;
        }
    }

    writer.finish()?;
    Ok(())
}

/// Verifies every `.sh` file under `dir` uses LF line endings (no CRLF).
pub fn check_shell_scripts_lf(dir: &Path) -> Result<()> {
    let mut entries = Vec::new();
    collect_entries(dir, &mut entries)?;
    for path in entries {
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("sh") {
            let bytes = fs::read(&path)?;
            if bytes.windows(2).any(|w| w == b"\r\n") {
                bail!(
                    "{} contains CRLF line endings; module scripts must use LF",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

/// Recursively copies `src` directory contents into `dst`.
pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let name = entry.file_name();
        if name == ".gitignore" || name == ".active_pids" {
            continue;
        }
        let dst_path = dst.join(&name);
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if ty.is_file() {
            fs::copy(&src_path, &dst_path).with_context(|| {
                format!("failed to copy {} -> {}", src_path.display(), dst_path.display())
            })?;
            #[cfg(unix)]
            {
                let perms = fs::metadata(&src_path)?.permissions();
                fs::set_permissions(&dst_path, perms)?;
            }
        }
    }
    Ok(())
}

fn collect_entries(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        out.push(path.clone());
        if path.is_dir() {
            collect_entries(&path, out)?;
        }
    }
    Ok(())
}

fn file_mode(path: &Path, meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if mode != 0 {
            return mode;
        }
    }
    if path.extension().and_then(|e| e.to_str()) == Some("sh") {
        0o755
    } else {
        0o644
    }
}
