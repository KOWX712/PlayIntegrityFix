// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix)
// Routing semantics mirror AOSP bionic `property_info_parser` / `contexts_split` and KernelSU2/ksu_props.

//! Pure-Rust Android property context router (Android 9–17 `Serialized` + Android 8 `Split`).
//!
//! Reads `/dev/__properties__/property_info` (or text `property_contexts` on Android 8)
//! using plain file I/O with zero bionic side effects (never re-invokes `__system_properties_init`).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const SUPPORTED_VERSION: u32 = 2;
const DEFAULT_CONTEXT: &str = "u:object_r:default_prop:s0";
const PRE_SPLIT_CONTEXT: &str = "u:object_r:properties_device:s0";

pub struct PropertyContext {
    storage: ContextStorage,
    props_dir: PathBuf,
}

enum ContextStorage {
    Serialized(SerializedContext),
    Split(SplitContext),
    PreSplit,
}

impl PropertyContext {
    pub fn load_default() -> io::Result<Self> {
        Self::new(Path::new("/dev/__properties__"), Path::new("/"))
    }

    pub fn new(props_dir: &Path, system_root: &Path) -> io::Result<Self> {
        let meta = fs::metadata(props_dir)?;
        let storage = if meta.is_dir() {
            let tree_file = props_dir.join("property_info");
            if tree_file.exists() {
                ContextStorage::Serialized(SerializedContext::load(&tree_file)?)
            } else {
                ContextStorage::Split(SplitContext::load(system_root)?)
            }
        } else {
            ContextStorage::PreSplit
        };
        Ok(Self {
            storage,
            props_dir: props_dir.to_path_buf(),
        })
    }

    pub fn context_for_name(&self, name: &str) -> &str {
        match &self.storage {
            ContextStorage::Serialized(sc) => sc.context_for_name(name),
            ContextStorage::Split(sc) => sc.context_for_name(name),
            ContextStorage::PreSplit => PRE_SPLIT_CONTEXT,
        }
    }

    pub fn area_path(&self, name: &str) -> String {
        match &self.storage {
            ContextStorage::PreSplit => self.props_dir.to_string_lossy().into_owned(),
            _ => self
                .props_dir
                .join(self.context_for_name(name))
                .to_string_lossy()
                .into_owned(),
        }
    }

    /// Returns the number of SELinux contexts when using `Serialized` storage (Android 9–17).
    pub fn serialized_num_contexts(&self) -> Option<usize> {
        match &self.storage {
            ContextStorage::Serialized(sc) => Some(sc.num_contexts()),
            _ => None,
        }
    }
}

struct SerializedContext {
    data: Vec<u8>,
}

impl SerializedContext {
    fn load(path: &Path) -> io::Result<Self> {
        let data = fs::read(path)?;
        if data.len() < 24 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "property_info file too small",
            ));
        }
        let min_ver = read_u32(&data, 4).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "property_info header truncated")
        })?;
        if min_ver > SUPPORTED_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unsupported property_info version {min_ver}"),
            ));
        }
        Ok(Self { data })
    }

    fn contexts_offset(&self) -> Option<usize> {
        let off = read_u32(&self.data, 12)? as usize;
        (off < self.data.len()).then_some(off)
    }

    fn root_offset(&self) -> Option<usize> {
        let off = read_u32(&self.data, 20)? as usize;
        (off + 28 <= self.data.len()).then_some(off)
    }

    fn num_contexts(&self) -> usize {
        self.contexts_offset()
            .and_then(|off| read_u32(&self.data, off))
            .unwrap_or(0) as usize
    }

    fn context(&self, index: usize) -> Option<&str> {
        let ctx_off = self.contexts_offset()?;
        let arr_off = ctx_off.checked_add(4)?;
        let str_off = read_u32(&self.data, arr_off.checked_add(index.checked_mul(4)?)?)? as usize;
        read_cstr(&self.data, str_off)
    }

    fn node_pe_offset(&self, node_off: usize) -> Option<usize> {
        Some(read_u32(&self.data, node_off)? as usize)
    }

    fn node_context_index(&self, node_off: usize) -> Option<u32> {
        let pe = self.node_pe_offset(node_off)?;
        read_u32(&self.data, pe.checked_add(8)?)
    }

    fn node_num_children(&self, node_off: usize) -> usize {
        read_u32(&self.data, node_off + 4).unwrap_or(0) as usize
    }

    fn node_child_offset(&self, node_off: usize, i: usize) -> Option<usize> {
        let arr = read_u32(&self.data, node_off.checked_add(8)?)? as usize;
        Some(read_u32(&self.data, arr.checked_add(i.checked_mul(4)?)?)? as usize)
    }

    fn node_child_name(&self, child_off: usize) -> Option<&str> {
        let pe = self.node_pe_offset(child_off)?;
        let name_off = read_u32(&self.data, pe)? as usize;
        read_cstr(&self.data, name_off)
    }

    fn check_prefix_match(&self, remaining: &str, node_off: usize, ctx_idx: &mut u32) {
        let n = node_off
            .checked_add(12)
            .and_then(|off| read_u32(&self.data, off))
            .unwrap_or(0) as usize;
        if n == 0 {
            return;
        }
        let Some(arr_off) = node_off
            .checked_add(16)
            .and_then(|off| read_u32(&self.data, off))
            .map(|v| v as usize)
        else {
            return;
        };
        let rem_bytes = remaining.as_bytes();
        for i in 0..n {
            let Some(pe_off) = read_u32(&self.data, arr_off + i * 4).map(|v| v as usize) else {
                return;
            };
            let Some(name_off) = read_u32(&self.data, pe_off).map(|v| v as usize) else {
                return;
            };
            let Some(prefix_len) = read_u32(&self.data, pe_off + 4).map(|v| v as usize) else {
                return;
            };
            let Some(ctx) = read_u32(&self.data, pe_off + 8) else {
                return;
            };
            if prefix_len > rem_bytes.len() {
                continue;
            }
            let Some(prefix_bytes) = self.data.get(name_off..name_off + prefix_len) else {
                return;
            };
            if rem_bytes[..prefix_len] == *prefix_bytes {
                if ctx != !0u32 {
                    *ctx_idx = ctx;
                }
                return;
            }
        }
    }

    fn find_child(&self, node_off: usize, piece: &str) -> Option<usize> {
        let n = self.node_num_children(node_off);
        if n == 0 {
            return None;
        }
        let piece_bytes = piece.as_bytes();
        let plen = piece_bytes.len();
        let mut lo = 0i32;
        let mut hi = n as i32 - 1;
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let child_off = self.node_child_offset(node_off, mid as usize)?;
            let child_name = self.node_child_name(child_off)?;
            match strncmp_piece(child_name.as_bytes(), piece_bytes, plen) {
                0 => return Some(child_off),
                x if x < 0 => lo = mid + 1,
                _ => hi = mid - 1,
            }
        }
        None
    }

    fn context_index(&self, name: &str) -> Option<usize> {
        let mut ctx_idx: u32 = !0u32;
        let mut remaining = name;
        let mut node_off = self.root_offset()?;

        loop {
            let node_ctx = self.node_context_index(node_off).unwrap_or(!0u32);
            if node_ctx != !0u32 {
                ctx_idx = node_ctx;
            }
            self.check_prefix_match(remaining, node_off, &mut ctx_idx);

            let Some(dot_pos) = remaining.find('.') else {
                break;
            };
            let piece = &remaining[..dot_pos];
            match self.find_child(node_off, piece) {
                Some(child_off) => {
                    node_off = child_off;
                    remaining = &remaining[dot_pos + 1..];
                }
                None => break,
            }
        }

        let n_exact = node_off
            .checked_add(20)
            .and_then(|off| read_u32(&self.data, off))
            .unwrap_or(0) as usize;
        if n_exact > 0 {
            let arr_off = read_u32(&self.data, node_off.checked_add(24)?)? as usize;
            for i in 0..n_exact {
                let pe_off = read_u32(&self.data, arr_off + i * 4)? as usize;
                let name_off = read_u32(&self.data, pe_off)? as usize;
                let exact_name = read_cstr(&self.data, name_off)?;
                if exact_name == remaining {
                    let ctx = read_u32(&self.data, pe_off + 8)?;
                    if ctx != !0u32 {
                        ctx_idx = ctx;
                    }
                    return (ctx_idx != !0u32).then_some(ctx_idx as usize);
                }
            }
        }

        self.check_prefix_match(remaining, node_off, &mut ctx_idx);
        (ctx_idx != !0u32).then_some(ctx_idx as usize)
    }

    fn context_for_name(&self, name: &str) -> &str {
        self.context_index(name)
            .and_then(|idx| self.context(idx))
            .unwrap_or(DEFAULT_CONTEXT)
    }
}

struct PrefixEntry {
    prefix: String,
    context: String,
}

struct SplitContext {
    prefixes: Vec<PrefixEntry>,
}

impl SplitContext {
    fn load(system_root: &Path) -> io::Result<Self> {
        let mut prefixes = Vec::new();

        let legacy = system_root.join("property_contexts");
        if legacy.exists() {
            Self::load_file(&legacy, &mut prefixes)?;
            return Ok(Self { prefixes });
        }

        let plat = system_root.join("system/etc/selinux/plat_property_contexts");
        if plat.exists() {
            Self::load_file(&plat, &mut prefixes)?;
            let vendor = system_root.join("vendor/etc/selinux/vendor_property_contexts");
            if vendor.exists() {
                let _ = Self::load_file(&vendor, &mut prefixes);
            } else {
                let nonplat = system_root.join("vendor/etc/selinux/nonplat_property_contexts");
                let _ = Self::load_file(&nonplat, &mut prefixes);
            }
        } else {
            let plat2 = system_root.join("plat_property_contexts");
            if plat2.exists() {
                Self::load_file(&plat2, &mut prefixes)?;
            } else {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "no property_contexts file found",
                ));
            }
            let vendor2 = system_root.join("vendor_property_contexts");
            if vendor2.exists() {
                let _ = Self::load_file(&vendor2, &mut prefixes);
            } else {
                let nonplat2 = system_root.join("nonplat_property_contexts");
                let _ = Self::load_file(&nonplat2, &mut prefixes);
            }
        }

        Ok(Self { prefixes })
    }

    fn load_file(path: &Path, prefixes: &mut Vec<PrefixEntry>) -> io::Result<()> {
        let content = fs::read_to_string(path)?;
        for line in content.lines() {
            let line = match line.split_once('#') {
                Some((before, _)) => before,
                None => line,
            };
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let Some(prefix) = parts.next() else { continue };
            let Some(context) = parts.next() else {
                continue;
            };
            if prefix.starts_with("ctl.") {
                continue;
            }
            let plen = prefix.len();
            let pos = prefixes
                .iter()
                .position(|e| e.prefix == "*" || e.prefix.len() < plen)
                .unwrap_or(prefixes.len());
            prefixes.insert(
                pos,
                PrefixEntry {
                    prefix: prefix.to_string(),
                    context: context.to_string(),
                },
            );
        }
        Ok(())
    }

    fn context_for_name(&self, name: &str) -> &str {
        for entry in &self.prefixes {
            if entry.prefix == "*" || name.starts_with(entry.prefix.as_str()) {
                return &entry.context;
            }
        }
        DEFAULT_CONTEXT
    }
}

#[inline]
fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_ne_bytes(bytes))
}

fn read_cstr(data: &[u8], offset: usize) -> Option<&str> {
    let slice = data.get(offset..)?;
    let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    std::str::from_utf8(&slice[..len]).ok()
}

fn strncmp_piece(child: &[u8], piece: &[u8], n: usize) -> i32 {
    for (i, &pb) in piece.iter().enumerate().take(n) {
        let cb = child.get(i).copied().unwrap_or(0);
        if cb < pb {
            return -1;
        }
        if cb > pb {
            return 1;
        }
    }
    if child.len() > n { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_context_longest_prefix_wins() {
        let mut prefixes = Vec::new();
        let tmp = std::env::temp_dir().join("pif_test_prop_ctx");
        fs::write(
            &tmp,
            "# comment\n\
             * u:object_r:default_prop:s0\n\
             ro.build. u:object_r:build_prop:s0\n\
             ro.build.fingerprint u:object_r:exported_default_prop:s0\n\
             ctl.start u:object_r:ctl_start_prop:s0\n",
        )
        .unwrap();
        SplitContext::load_file(&tmp, &mut prefixes).unwrap();
        let _ = fs::remove_file(&tmp);

        let sc = SplitContext { prefixes };
        assert_eq!(
            sc.context_for_name("ro.build.fingerprint"),
            "u:object_r:exported_default_prop:s0"
        );
        assert_eq!(sc.context_for_name("ro.build.id"), "u:object_r:build_prop:s0");
        assert_eq!(sc.context_for_name("foo.bar"), "u:object_r:default_prop:s0");
    }
}
