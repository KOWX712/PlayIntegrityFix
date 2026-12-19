// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Property-area cloning, Tier 3 in-place COW fallback, sealing, and stack-local state.

use std::{collections::BTreeMap, ffi::c_void};

use anyhow::{Result, bail};
use rustix::mm::{MapFlags, MprotectFlags, ProtFlags, mmap, mprotect, munmap};

use crate::{
    pif_info, pif_warn,
    procmaps::{self, PROP_AREA_PREFIX},
    prop_area::{AnonPropArea, PropAreaView},
    prop_backend::PropBackend,
};

use super::{
    anon_name::{
        CLONE_ANON_NAME_STR, anon_naming_available, anon_vmas_named, anonymous_mapping,
        name_anon_vma, set_anon_name,
    },
    relabel::readable_context_label,
};

#[derive(Clone, Debug)]
pub struct PropAreaMapping {
    pub start: usize,
    pub end: usize,
    pub path: String,
    pub offset: u64,
}

impl PropAreaMapping {
    pub fn size(&self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

pub fn collect_prop_area_mappings() -> Vec<PropAreaMapping> {
    let Ok(text) = std::fs::read_to_string(procmaps::SELF_MAPS) else {
        return Vec::new();
    };
    procmaps::regions(&text)
        .filter(|r| r.path.starts_with(PROP_AREA_PREFIX) && r.offset == 0)
        .map(|r| PropAreaMapping {
            start: r.start,
            end: r.end,
            path: r.path.to_string(),
            offset: r.offset,
        })
        .collect()
}

pub fn is_build_area(path: &str) -> bool {
    path.contains("build_prop")
        || path.contains("build_odm_prop")
        || path.contains("build_vendor_prop")
        || path.contains("default_prop")
}

struct AreaClone {
    orig_start: usize,
    clone_start: usize,
    clone_end: usize,
    writable: bool,
}

impl AreaClone {
    fn size(&self) -> usize {
        self.clone_end - self.clone_start
    }

    fn contains(&self, addr: usize) -> bool {
        addr >= self.clone_start && addr < self.clone_end
    }
}

struct InplaceRange {
    start: usize,
    end: usize,
}

/// Stack-owned state for a single `apply_cow_spoof` pass (avoids `thread_local!` TLS keys).
#[derive(Default)]
pub struct CowState {
    clones: Vec<AreaClone>,
    inplace_ranges: Vec<InplaceRange>,
    pub prefix_area_cache: BTreeMap<String, Vec<String>>,
}

impl CowState {
    pub fn open_view(addr: usize, size: usize) -> Result<PropAreaView> {
        unsafe { PropAreaView::from_raw(addr, size) }
    }

    pub fn readonly_view(mapping: &PropAreaMapping) -> Option<PropAreaView> {
        Self::open_view(mapping.start, mapping.size()).ok()
    }

    pub fn original_area_start(&self, addr: usize, mappings: &[PropAreaMapping]) -> Option<usize> {
        self.clones
            .iter()
            .find(|cl| cl.contains(addr))
            .map(|cl| cl.orig_start)
            .or_else(|| {
                mappings
                    .iter()
                    .find(|m| addr >= m.start && addr < m.end)
                    .map(|m| m.start)
            })
    }

    pub fn writable_area_for(
        &mut self,
        addr: usize,
        mappings: &[PropAreaMapping],
        backend: Option<&PropBackend>,
    ) -> Result<(usize, usize)> {
        if let Some(range) = self.writable_clone(|cl| cl.contains(addr)) {
            return Ok(range);
        }
        let mapping = mappings
            .iter()
            .find(|m| addr >= m.start && addr < m.end)
            .ok_or_else(|| anyhow::anyhow!("prop_info @{addr:#x} not in any prop area mapping"))?;
        self.writable_area_for_mapping(mapping, backend)
    }

    pub fn writable_area_for_mapping(
        &mut self,
        mapping: &PropAreaMapping,
        backend: Option<&PropBackend>,
    ) -> Result<(usize, usize)> {
        let size = mapping.size();
        if let Some(range) = self.writable_clone(|cl| cl.orig_start == mapping.start) {
            return Ok(range);
        }
        match backend {
            Some(b) => {
                if !b.references_area(mapping.start) {
                    bail!(
                        "no context node references {:#x} ({})",
                        mapping.start,
                        mapping.path
                    );
                }
                let clone_start = self.create_area_clone(mapping, b)?;
                Ok((clone_start, size))
            }
            None => {
                self.ensure_inplace_private(mapping)?;
                Ok((mapping.start, size))
            }
        }
    }

    fn writable_clone(&mut self, pred: impl Fn(&AreaClone) -> bool) -> Option<(usize, usize)> {
        let cl = self.clones.iter_mut().find(|cl| pred(cl))?;
        if !cl.writable {
            let _ = unsafe {
                mprotect(
                    cl.clone_start as *mut c_void,
                    cl.size(),
                    MprotectFlags::READ | MprotectFlags::WRITE,
                )
            };
            cl.writable = true;
        }
        Some((cl.clone_start, cl.size()))
    }

    fn create_area_clone(
        &mut self,
        mapping: &PropAreaMapping,
        backend: &PropBackend,
    ) -> Result<usize> {
        let size = mapping.size();
        let ptr = unsafe { anonymous_mapping(size) }
            .map_err(|e| anyhow::anyhow!("anonymous clone mmap failed: {e}"))?;
        unsafe {
            std::ptr::copy_nonoverlapping(mapping.start as *const u8, ptr.cast::<u8>(), size);
        }
        let clone = ptr as usize;
        let nodes =
            backend.repoint_area_and_relabel(mapping.start, clone, readable_context_label());
        if nodes == 0 {
            let _ = unsafe { munmap(ptr, size) };
            bail!("no context node references {:#x}", mapping.start);
        }

        self.clones.push(AreaClone {
            orig_start: mapping.start,
            clone_start: clone,
            clone_end: clone + size,
            writable: true,
        });

        pif_info!(
            "cloned prop area {} [{:#x}-{:#x}] -> [{:#x}-{:#x}] ({nodes} node(s))",
            mapping.path,
            mapping.start,
            mapping.end,
            clone,
            clone + size
        );
        Ok(clone)
    }

    /// Tier 3 fallback: in-place `MAP_PRIVATE | MAP_FIXED` remap (re-sealed to `PROT_READ`
    /// when `seal_all()` finishes).
    fn ensure_inplace_private(&mut self, mapping: &PropAreaMapping) -> Result<()> {
        if self
            .inplace_ranges
            .iter()
            .any(|r| mapping.start >= r.start && mapping.start < r.end)
        {
            return Ok(());
        }

        let fd = rustix::fs::open(
            mapping.path.as_str(),
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|e| anyhow::anyhow!("open({}): {e}", mapping.path))?;

        let ret = unsafe {
            mmap(
                mapping.start as *mut c_void,
                mapping.size(),
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::PRIVATE | MapFlags::FIXED,
                &fd,
                mapping.offset,
            )
        };
        drop(fd);

        if let Err(e) = ret {
            bail!("in-place COW remap failed for {}: {e}", mapping.path);
        }

        self.inplace_ranges.push(InplaceRange {
            start: mapping.start,
            end: mapping.end,
        });
        pif_info!(
            "in-place COW remapped {} [{:#x}-{:#x}]",
            mapping.path,
            mapping.start,
            mapping.end
        );
        Ok(())
    }

    /// Labels & seals all private clones back to `PROT_READ`, and restores `PROT_READ`
    /// on any Tier 3 in-place COW fallback mappings.
    pub fn seal_all(&mut self) {
        if !self.clones.is_empty() {
            for cl in &mut self.clones {
                let (addr, size) = (cl.clone_start as *mut c_void, cl.size());
                name_anon_vma(addr, size);
                let _ = unsafe { mprotect(addr, size, MprotectFlags::READ) };
                cl.writable = false;
            }

            let starts: Vec<usize> = self.clones.iter().map(|cl| cl.clone_start).collect();
            let named = anon_vmas_named(&starts, CLONE_ANON_NAME_STR);

            for (cl, &is_named) in self.clones.iter_mut().zip(&named) {
                if is_named {
                    pif_info!("sealed clone @{:#x} size={:#x} r--p [anon:linker_alloc]", cl.clone_start, cl.size());
                } else if anon_naming_available() {
                    // Some older OEM 4.x kernels drop VMA name on mprotect(RO); re-apply name.
                    let (addr, size) = (cl.clone_start as *mut c_void, cl.size());
                    let _ = unsafe {
                        mprotect(addr, size, MprotectFlags::READ | MprotectFlags::WRITE)
                    };
                    set_anon_name(addr, size);
                    cl.writable = true;
                    pif_info!("sealed clone @{:#x} fallback rw-p named", cl.clone_start);
                } else {
                    pif_info!("sealed clone @{:#x} size={:#x} r--p unnamed", cl.clone_start, cl.size());
                }
            }
        }

        for r in &self.inplace_ranges {
            let size = r.end - r.start;
            if let Err(e) = unsafe { mprotect(r.start as *mut c_void, size, MprotectFlags::READ) } {
                pif_warn!(
                    "mprotect(PROT_READ) failed for in-place COW @{:#x}: {e}",
                    r.start
                );
            }
        }
    }

    /// Allocates a private anonymous serial area so `PropAreaView::update()` never
    /// touches the shared `/dev/__properties__/properties_serial` mapping.
    pub fn prepare_serial_area(mappings: &[PropAreaMapping]) -> Result<AnonPropArea> {
        let serial_mapping = mappings
            .iter()
            .find(|m| m.path.ends_with("/properties_serial"))
            .ok_or_else(|| anyhow::anyhow!("properties_serial mapping not found"))?;
        let src = Self::open_view(serial_mapping.start, serial_mapping.size())?;
        AnonPropArea::new_like(&src)
    }
}
