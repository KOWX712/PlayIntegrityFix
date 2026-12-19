// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix arm64/armv7/x86_64 multi-ABI support)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Runtime discovery of bionic's `ContextsSerialized::context_nodes_` table
//! across `arm64-v8a`, `armeabi-v7a` (Thumb-2 & ARM-32), and `x86_64`.
//!
//! Uses a three-tier strategy:
//! 1. Per-architecture instruction decode of `__system_property_find` + `SystemProperties::Find`.
//! 2. Architecture-independent structural fallback scanning `libc.so` `.data`/`.bss` and
//!    `[anon:System property context nodes]` anchored by live `__system_property_find` probe.
//! 3. If resolution fails (e.g., Android 8 `ContextsSplit`), callers gracefully fall back to
//!    in-place `MAP_PRIVATE` COW remap + `mprotect(PROT_READ)`.

use std::{collections::BTreeSet, ffi::CString, mem::size_of, sync::OnceLock};

use anyhow::{Context, Result, bail};

use crate::{
    pif_info, pif_warn,
    procmaps::{self, PROP_AREA_PREFIX, Region},
    sys::{FnSystemPropertyFind, system_property_find},
};

const PTR_SIZE: usize = size_of::<usize>();
const SCAN_WINDOW: usize = 0x600;
const CONTEXT_NODES_VMA_TAG: &str = "[anon:System property context nodes]";

#[cfg(target_pointer_width = "64")]
const STRIDE_CANDIDATES: &[usize] = &[0x28, 0x20, 0x30, 0x18, 0x38, 0x40, 0x48, 0x50];

#[cfg(target_pointer_width = "32")]
const STRIDE_CANDIDATES: &[usize] = &[0x18, 0x14, 0x1c, 0x10, 0x20, 0x24, 0x28];

const PROBE_KEYS: &[&str] = &[
    "ro.build.id",
    "ro.product.model",
    "ro.hardware",
    "ro.build.version.sdk",
];

// ── /proc/self/maps binary-search index ──────────────────────────────────────

struct Maps<'a> {
    regions: Vec<Region<'a>>,
}

impl<'a> Maps<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let regions: Vec<Region<'a>> = procmaps::regions(text).collect();
        if regions.is_empty() || !regions.windows(2).all(|w| w[0].end <= w[1].start) {
            return None;
        }
        Some(Self { regions })
    }

    fn readable(&self, addr: usize, len: usize) -> bool {
        if addr == 0 {
            return false;
        }
        let Some(end) = addr.checked_add(len) else {
            return false;
        };
        self.region_of(addr)
            .is_some_and(|r| r.readable() && end <= r.end)
    }

    fn region_of(&self, addr: usize) -> Option<&Region<'a>> {
        let idx = self.regions.partition_point(|r| r.end <= addr);
        self.regions.get(idx).filter(|r| r.contains(addr))
    }

    fn prop_area_starts(&self) -> BTreeSet<usize> {
        self.regions
            .iter()
            .filter(|r| r.path.starts_with(PROP_AREA_PREFIX) && r.offset == 0)
            .map(|r| r.start)
            .collect()
    }
}

// ── Raw memory helpers (pointer-width generic) ───────────────────────────────

#[inline]
unsafe fn read_u8(addr: usize) -> u8 {
    unsafe { (addr as *const u8).read() }
}

#[inline]
#[allow(dead_code)]
unsafe fn read_u16(addr: usize) -> u16 {
    unsafe { (addr as *const u16).read_unaligned() }
}

#[inline]
#[allow(dead_code)]
unsafe fn read_u32(addr: usize) -> u32 {
    unsafe { (addr as *const u32).read_unaligned() }
}

#[inline]
unsafe fn read_usize(addr: usize) -> usize {
    unsafe { (addr as *const usize).read_unaligned() }
}

#[inline]
unsafe fn write_usize(addr: usize, val: usize) {
    unsafe { (addr as *mut usize).write_unaligned(val) };
}

pub struct PropBackend {
    contexts: usize,
    count: usize,
    stride: usize,
    pa_off: usize,
    context_off: Option<usize>,
}

static BACKEND: OnceLock<PropBackend> = OnceLock::new();

impl PropBackend {
    /// Cached resolution (must run before any private area clone repoints `pa_`).
    pub fn resolve_cached(expected_num_contexts: Option<usize>) -> Result<&'static Self> {
        if let Some(b) = BACKEND.get() {
            return Ok(b);
        }
        let resolved = Self::resolve(expected_num_contexts)?;
        Ok(BACKEND.get_or_init(|| resolved))
    }

    pub fn resolve(expected_num_contexts: Option<usize>) -> Result<Self> {
        let maps_text = std::fs::read_to_string(procmaps::SELF_MAPS).unwrap_or_default();
        let Some(maps) = Maps::parse(&maps_text) else {
            bail!("/proc/self/maps unreadable or malformed");
        };

        let find_fn =
            system_property_find().with_context(|| "dlsym(__system_property_find) failed")?;
        let wrapper = find_fn as usize;

        let area_starts = maps.prop_area_starts();
        if area_starts.len() < 4 {
            bail!(
                "too few /dev/__properties__ mappings ({})",
                area_starts.len()
            );
        }
        let probe = probe_area_start(find_fn, &maps);
        pif_info!(
            "prop backend: {} prop areas, probe={:x?}, ptr_size={PTR_SIZE}",
            area_starts.len(),
            probe
        );

        if let Ok(singleton) = find_singleton_arch(wrapper, &maps) {
            let (backend, _src) = find_backend_arch(wrapper, singleton, &maps);
            pif_info!("prop backend (tier1): singleton={singleton:#x} backend={backend:#x} ({_src})");
            if let Ok(arr) = find_context_array(backend, &maps, &area_starts, probe) {
                return Ok(Self::from_array(arr, &maps));
            }
            if backend != singleton
                && let Ok(arr) = find_context_array(singleton, &maps, &area_starts, probe)
            {
                return Ok(Self::from_array(arr, &maps));
            }
            pif_warn!("prop backend: tier1 decode located singleton but context array validation failed");
        }

        // fallback (VMA name + libc .data/.bss scan)
        if let Some(arr) =
            find_context_array_fallback(wrapper, &maps, &area_starts, probe, expected_num_contexts)
        {
            pif_info!(
                "prop backend (tier2 fallback): contexts={:#x} count={} stride={:#x} pa_off={:#x}",
                arr.base,
                arr.count,
                arr.stride,
                arr.pa_off
            );
            return Ok(Self::from_array(arr, &maps));
        }

        bail!("no self-consistent bionic ContextNode array found")
    }

    fn from_array(arr: ContextArray, maps: &Maps<'_>) -> Self {
        let candidate_ctx = arr.pa_off.checked_sub(PTR_SIZE);
        let context_off = candidate_ctx.filter(|&off| {
            verify_context_strings(arr.base, arr.count, arr.stride, arr.pa_off, off, maps)
        });
        pif_info!(
            "prop backend ready: contexts={:#x} count={} stride={:#x} pa_off={:#x} ctx_off={:x?}",
            arr.base,
            arr.count,
            arr.stride,
            arr.pa_off,
            context_off
        );
        Self {
            contexts: arr.base,
            count: arr.count,
            stride: arr.stride,
            pa_off: arr.pa_off,
            context_off,
        }
    }

    pub fn references_area(&self, addr: usize) -> bool {
        (0..self.count).any(|i| self.node_area(i) == addr)
    }

    pub fn node_count(&self) -> usize {
        self.count
    }

    pub fn node_area(&self, idx: usize) -> usize {
        if idx >= self.count {
            return 0;
        }
        let slot = self.contexts + idx * self.stride + self.pa_off;
        unsafe { read_usize(slot) }
    }

    pub fn set_node_area(&self, idx: usize, addr: usize) {
        if idx >= self.count {
            return;
        }
        let slot = self.contexts + idx * self.stride + self.pa_off;
        unsafe { write_usize(slot, addr) };
    }

    pub fn set_node_context(&self, idx: usize, ptr: usize) {
        let Some(ctx_off) = self.context_off else {
            return;
        };
        if idx >= self.count {
            return;
        }
        let slot = self.contexts + idx * self.stride + ctx_off;
        unsafe { write_usize(slot, ptr) };
    }

    pub fn repoint_area_and_relabel(&self, from: usize, to: usize, label: usize) -> usize {
        let mut updated = 0;
        for i in 0..self.count {
            if self.node_area(i) == from {
                self.set_node_area(i, to);
                self.set_node_context(i, label);
                updated += 1;
            }
        }
        updated
    }
}

fn probe_area_start(find: FnSystemPropertyFind, maps: &Maps<'_>) -> Option<usize> {
    for &key in PROBE_KEYS {
        let Ok(ckey) = CString::new(key) else {
            continue;
        };
        let pi = unsafe { find(ckey.as_ptr()) };
        if pi.is_null() {
            continue;
        }
        if let Some(r) = maps.region_of(pi as usize)
            && r.path.starts_with(PROP_AREA_PREFIX)
            && r.offset == 0
        {
            return Some(r.start);
        }
    }
    None
}

// Context array validation & Tier 2 fallback

struct ContextArray {
    base: usize,
    count: usize,
    stride: usize,
    pa_off: usize,
}

fn find_context_array(
    backend: usize,
    maps: &Maps<'_>,
    area_starts: &BTreeSet<usize>,
    probe: Option<usize>,
) -> Result<ContextArray> {
    for field_off in (0..SCAN_WINDOW).step_by(PTR_SIZE) {
        if !maps.readable(backend + field_off, PTR_SIZE * 2) {
            break;
        }
        let base = unsafe { read_usize(backend + field_off) };
        let count = unsafe { read_usize(backend + field_off + PTR_SIZE) };
        if let Some(arr) = try_validate_base_count(base, count, maps, area_starts, probe) {
            return Ok(arr);
        }
    }
    bail!("no self-consistent context array in backend @{backend:#x}")
}

fn try_validate_base_count(
    base: usize,
    count: usize,
    maps: &Maps<'_>,
    area_starts: &BTreeSet<usize>,
    probe: Option<usize>,
) -> Option<ContextArray> {
    if !(8..=4096).contains(&count) || (base & (PTR_SIZE - 1)) != 0 || !maps.readable(base, PTR_SIZE)
    {
        return None;
    }
    for &stride in STRIDE_CANDIDATES {
        let Some(span) = (count - 1)
            .checked_mul(stride)
            .and_then(|s| s.checked_add(PTR_SIZE))
        else {
            continue;
        };
        if !maps.readable(base, span) {
            continue;
        }
        for pa_off in (0..stride).step_by(PTR_SIZE) {
            if validate_context_array(base, count, stride, pa_off, area_starts, probe) {
                return Some(ContextArray {
                    base,
                    count,
                    stride,
                    pa_off,
                });
            }
        }
    }
    None
}

fn validate_context_array(
    base: usize,
    count: usize,
    stride: usize,
    pa_off: usize,
    area_starts: &BTreeSet<usize>,
    probe: Option<usize>,
) -> bool {
    let mut nonzero = 0usize;
    let mut distinct = BTreeSet::new();
    let mut has_probe = probe.is_none();

    for i in 0..count {
        let v = unsafe { read_usize(base + i * stride + pa_off) };
        if v == 0 {
            continue;
        }
        if !area_starts.contains(&v) {
            return false;
        }
        nonzero += 1;
        distinct.insert(v);
        if Some(v) == probe {
            has_probe = true;
        }
    }

    nonzero >= 3 && distinct.len() >= 2 && has_probe
}

/// Confirms that `ContextNode::context_` at `ctx_off` actually points to readable
/// ASCII SELinux context names (e.g. `u:object_r:...`) on populated nodes.
fn verify_context_strings(
    base: usize,
    count: usize,
    stride: usize,
    pa_off: usize,
    ctx_off: usize,
    maps: &Maps<'_>,
) -> bool {
    let mut checked = 0usize;
    for i in 0..count {
        let pa = unsafe { read_usize(base + i * stride + pa_off) };
        if pa == 0 {
            continue;
        }
        let ctx_ptr = unsafe { read_usize(base + i * stride + ctx_off) };
        if !looks_like_context_str(ctx_ptr, maps) {
            return false;
        }
        checked += 1;
        if checked >= 4 {
            break;
        }
    }
    checked > 0
}

fn looks_like_context_str(ptr: usize, maps: &Maps<'_>) -> bool {
    if !maps.readable(ptr, 8) {
        return false;
    }
    let mut len = 0usize;
    while len < 128 && maps.readable(ptr + len, 1) {
        let b = unsafe { read_u8(ptr + len) };
        if b == 0 {
            return len >= 4;
        }
        if !(0x21..=0x7e).contains(&b) {
            return false;
        }
        len += 1;
    }
    false
}

/// Tier 2 arch-independent fallback:
/// 1. Check `[anon:System property context nodes]` VMA(s) directly if `expected_num_contexts` is known.
/// 2. Scan `libc.so`'s writable `.data` and immediately following `[anon:.bss]` segments for
///    page-aligned `(context_nodes_, num_context_nodes_)` pairs validated against `probe`.
fn find_context_array_fallback(
    wrapper: usize,
    maps: &Maps<'_>,
    area_starts: &BTreeSet<usize>,
    probe: Option<usize>,
    expected_num_contexts: Option<usize>,
) -> Option<ContextArray> {
    // 2a. Direct check of named bionic context-nodes VMA
    if let Some(count) = expected_num_contexts {
        for r in &maps.regions {
            if r.writable()
                && r.path == CONTEXT_NODES_VMA_TAG
                && let Some(arr) = try_validate_base_count(r.start, count, maps, area_starts, probe)
            {
                return Some(arr);
            }
        }
    }

    // 2b. Scan libc's writable data/bss segments
    let code_addr = wrapper & !1;
    let code_region = maps.region_of(code_addr)?;
    let named_starts: BTreeSet<usize> = maps
        .regions
        .iter()
        .filter(|r| r.writable() && r.path == CONTEXT_NODES_VMA_TAG)
        .map(|r| r.start)
        .collect();

    let mut libc_rw_regions = Vec::new();
    for (idx, r) in maps.regions.iter().enumerate() {
        if r.same_file(code_region) && r.writable() {
            libc_rw_regions.push(*r);
            if let Some(next) = maps.regions.get(idx + 1)
                && next.writable()
                && next.inode == 0
                && next.start == r.end
                && next.size() <= 2 * 1024 * 1024
            {
                libc_rw_regions.push(*next);
            }
        }
    }

    let mut fallback_match: Option<ContextArray> = None;
    for r in libc_rw_regions {
        if r.size() < PTR_SIZE * 2 {
            continue;
        }
        let limit = r.end - PTR_SIZE * 2;
        let mut addr = r.start;
        while addr <= limit {
            let base = unsafe { read_usize(addr) };
            let count = unsafe { read_usize(addr + PTR_SIZE) };
            // ContextsSerialized allocates context_nodes_ with mmap() -> page-aligned.
            if (base & 0xfff) == 0
                && (8..=4096).contains(&count)
                && let Some(arr) = try_validate_base_count(base, count, maps, area_starts, probe)
            {
                if named_starts.contains(&base) {
                    return Some(arr);
                }
                if fallback_match.is_none() {
                    fallback_match = Some(arr);
                }
            }
            addr += PTR_SIZE;
        }
    }

    fallback_match
}

fn is_valid_singleton(target: usize, code: &Region<'_>, maps: &Maps<'_>) -> bool {
    let Some(region) = maps.region_of(target) else {
        return false;
    };
    if !region.writable() || !maps.readable(target, PTR_SIZE * 2) {
        return false;
    }
    let vptr = unsafe { read_usize(target) };
    let Some(vptr_region) = maps.region_of(vptr) else {
        return false;
    };
    maps.readable(vptr, PTR_SIZE) && vptr_region.same_file(code)
}

// ── Tier 1 Arch Dispatch ─────────────────────────────────────────────────────

fn find_singleton_arch(wrapper: usize, maps: &Maps<'_>) -> Result<usize> {
    #[cfg(target_arch = "aarch64")]
    {
        aarch64::find_singleton(wrapper, maps)
    }
    #[cfg(target_arch = "x86_64")]
    {
        x86_64::find_singleton(wrapper, maps)
    }
    #[cfg(target_arch = "arm")]
    {
        arm32::find_singleton(wrapper, maps)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64", target_arch = "arm")))]
    {
        let _ = (wrapper, maps);
        bail!("unsupported architecture for tier1 decode")
    }
}

fn find_backend_arch(wrapper: usize, singleton: usize, maps: &Maps<'_>) -> (usize, &'static str) {
    let decoded = {
        #[cfg(target_arch = "aarch64")]
        {
            aarch64::find_tail_call(wrapper, maps)
                .and_then(|f| aarch64::decode_find_layout(f, maps))
        }
        #[cfg(target_arch = "x86_64")]
        {
            x86_64::find_tail_call(wrapper, maps).and_then(|f| x86_64::decode_find_layout(f, maps))
        }
        #[cfg(target_arch = "arm")]
        {
            arm32::find_tail_call(wrapper, maps).and_then(|f| arm32::decode_find_layout(f, maps))
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64", target_arch = "arm")))]
        {
            let _ = (wrapper, maps);
            None
        }
    };

    if let Some((inited_off, backend_off)) = decoded {
        let inited =
            maps.readable(singleton + inited_off, 1) && unsafe { read_u8(singleton + inited_off) } == 1;
        if inited && maps.readable(singleton + backend_off, PTR_SIZE) {
            let backend = unsafe { read_usize(singleton + backend_off) };
            if maps.readable(backend, PTR_SIZE * 2) {
                return (backend, "decoded from SystemProperties::Find");
            }
        }
    }

    (singleton, "fallback: backend == singleton")
}

// ── AArch64 Decoder ──────────────────────────────────────────────────────────

#[allow(dead_code)]
mod aarch64 {
    use super::*;

    pub(super) fn decode_adr(insn: u32, pc: usize) -> Option<usize> {
        if insn & 0x9f00_0000 != 0x1000_0000 {
            return None;
        }
        let immlo = ((insn >> 29) & 0x3) as i64;
        let immhi = ((insn >> 5) & 0x7_ffff) as i64;
        let imm = (((immhi << 2) | immlo) << 43) >> 43;
        Some(pc.wrapping_add(imm as usize))
    }

    pub(super) fn decode_adrp(insn: u32, pc: usize) -> Option<(u32, usize)> {
        if insn & 0x9f00_0000 != 0x9000_0000 {
            return None;
        }
        let immlo = ((insn >> 29) & 0x3) as i64;
        let immhi = ((insn >> 5) & 0x7_ffff) as i64;
        let imm = (((immhi << 2) | immlo) << 43) >> 43;
        let rd = insn & 0x1f;
        let page = (pc & !0xfff).wrapping_add((imm << 12) as usize);
        Some((rd, page))
    }

    pub(super) fn decode_add_imm64(insn: u32) -> Option<(u32, u32, usize)> {
        if insn & 0xff80_0000 != 0x9100_0000 {
            return None;
        }
        let shift = (insn >> 22) & 1;
        let imm12 = ((insn >> 10) & 0xfff) as usize;
        let rn = (insn >> 5) & 0x1f;
        let rd = insn & 0x1f;
        Some((rd, rn, imm12 << (shift * 12)))
    }

    pub(super) fn decode_b(insn: u32, pc: usize) -> Option<usize> {
        if insn & 0xfc00_0000 != 0x1400_0000 {
            return None;
        }
        let imm = (((insn & 0x03ff_ffff) as i32) << 6) >> 6;
        Some(pc.wrapping_add((imm as i64 * 4) as usize))
    }

    pub(super) fn decode_ldst_imm(insn: u32) -> Option<(u32, u32, u32, u32, u32)> {
        if insn & 0x3f00_0000 != 0x3900_0000 {
            return None;
        }
        Some((
            insn >> 30,
            (insn >> 22) & 0x3,
            (insn >> 10) & 0xfff,
            (insn >> 5) & 0x1f,
            insn & 0x1f,
        ))
    }

    pub(super) fn find_singleton(wrapper: usize, maps: &Maps<'_>) -> Result<usize> {
        let code = maps
            .region_of(wrapper)
            .ok_or_else(|| anyhow::anyhow!("__system_property_find not mapped"))?;

        let mut adrp_pages: [Option<usize>; 32] = [None; 32];
        for i in 0..32 {
            let pc = wrapper + i * 4;
            if !maps.readable(pc, 4) {
                break;
            }
            let insn = unsafe { read_u32(pc) };
            if let Some(target) = decode_adr(insn, pc)
                && is_valid_singleton(target, code, maps)
            {
                return Ok(target);
            }
            if let Some((rd, page)) = decode_adrp(insn, pc) {
                adrp_pages[rd as usize] = Some(page);
                continue;
            }
            if let Some((rd, rn, imm)) = decode_add_imm64(insn)
                && let Some(page) = adrp_pages[rn as usize]
            {
                let target = page.wrapping_add(imm);
                if is_valid_singleton(target, code, maps) {
                    return Ok(target);
                }
                adrp_pages[rd as usize] = None;
            }
        }
        bail!("no usable ADR/ADRP+ADD target in __system_property_find")
    }

    pub(super) fn find_tail_call(wrapper: usize, maps: &Maps<'_>) -> Option<usize> {
        let code = maps.region_of(wrapper)?;
        for i in 0..16 {
            let pc = wrapper + i * 4;
            if !maps.readable(pc, 4) {
                break;
            }
            let insn = unsafe { read_u32(pc) };
            if let Some(target) = decode_b(insn, pc)
                && let Some(r) = maps.region_of(target)
                && r.exec()
                && r.same_file(code)
            {
                return Some(target);
            }
        }
        None
    }

    pub(super) fn decode_find_layout(find_fn: usize, maps: &Maps<'_>) -> Option<(usize, usize)> {
        let mut inited_off = None;
        let mut backend_off = None;
        for i in 0..16 {
            let pc = find_fn + i * 4;
            if !maps.readable(pc, 4) {
                break;
            }
            let insn = unsafe { read_u32(pc) };
            let Some((size, opc, imm12, rn, _rt)) = decode_ldst_imm(insn) else {
                continue;
            };
            if opc != 1 || rn != 0 {
                continue;
            }
            match size {
                0 => {
                    inited_off.get_or_insert(imm12 as usize);
                }
                3 => {
                    backend_off.get_or_insert(imm12 as usize * 8);
                }
                _ => {}
            }
        }
        let (inited_off, backend_off) = (inited_off?, backend_off?);
        (backend_off < inited_off && inited_off > 0).then_some((inited_off, backend_off))
    }
}

// ── x86_64 Decoder ───────────────────────────────────────────────────────────

#[allow(dead_code)]
mod x86_64 {
    use super::*;

    /// Decodes a 7-byte RIP-relative `LEA r64, [rip + disp32]` at `bytes[0..7]`.
    pub(super) fn decode_rip_lea(bytes: &[u8], pc: usize) -> Option<usize> {
        if bytes.len() < 7 {
            return None;
        }
        let rex = bytes[0];
        if (rex != 0x48 && rex != 0x4c) || bytes[1] != 0x8d || (bytes[2] & 0xc7) != 0x05 {
            return None;
        }
        let disp = i32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]);
        Some(pc.wrapping_add(7).wrapping_add(disp as i64 as usize))
    }

    /// Decodes `JMP rel32` (`e9`) or `JMP rel8` (`eb`).
    pub(super) fn decode_jmp(bytes: &[u8], pc: usize) -> Option<usize> {
        if bytes.len() >= 5 && bytes[0] == 0xe9 {
            let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            return Some(pc.wrapping_add(5).wrapping_add(rel as i64 as usize));
        }
        if bytes.len() >= 2 && bytes[0] == 0xeb {
            let rel = bytes[1] as i8;
            return Some(pc.wrapping_add(2).wrapping_add(rel as i64 as usize));
        }
        None
    }

    /// Decodes `inited_` (byte load/cmp off `[rdi + disp]`) and `contexts_` (qword load off `[rdi + disp]`)
    /// from `SystemProperties::Find` machine code bytes.
    pub(super) fn decode_find_layout_bytes(buf: &[u8]) -> Option<(usize, usize)> {
        let mut inited_off: Option<usize> = None;
        let mut backend_off: Option<usize> = None;

        for i in 0..buf.len() {
            let rest = &buf[i..];
            // cmp byte ptr [rdi + disp32], imm8  (80 bf <disp32> <imm8>)
            if rest.len() >= 7 && rest[0] == 0x80 && rest[1] == 0xbf {
                let d = i32::from_le_bytes([rest[2], rest[3], rest[4], rest[5]]);
                if d > 0 {
                    inited_off.get_or_insert(d as usize);
                }
            }
            // cmp byte ptr [rdi + disp8], imm8   (80 7f <disp8> <imm8>)
            if rest.len() >= 4 && rest[0] == 0x80 && rest[1] == 0x7f {
                let d = rest[2] as i8;
                if d > 0 {
                    inited_off.get_or_insert(d as usize);
                }
            }
            // movzx r32, byte ptr [rdi + disp32] (0f b6 <modrm: (m&0xc7)==0x87> <disp32>)
            if rest.len() >= 7 && rest[0] == 0x0f && rest[1] == 0xb6 && (rest[2] & 0xc7) == 0x87 {
                let d = i32::from_le_bytes([rest[3], rest[4], rest[5], rest[6]]);
                if d > 0 {
                    inited_off.get_or_insert(d as usize);
                }
            }
            // mov r64, qword ptr [rdi + disp32]  (48|4c 8b <modrm: (m&0xc7)==0x87> <disp32>)
            if rest.len() >= 7
                && (rest[0] == 0x48 || rest[0] == 0x4c)
                && rest[1] == 0x8b
                && (rest[2] & 0xc7) == 0x87
            {
                let d = i32::from_le_bytes([rest[3], rest[4], rest[5], rest[6]]);
                if d > 0 {
                    backend_off.get_or_insert(d as usize);
                }
            }
            // mov r64, qword ptr [rdi + disp8]   (48|4c 8b <modrm: (m&0xc7)==0x47> <disp8>)
            if rest.len() >= 4
                && (rest[0] == 0x48 || rest[0] == 0x4c)
                && rest[1] == 0x8b
                && (rest[2] & 0xc7) == 0x47
            {
                let d = rest[3] as i8;
                if d > 0 {
                    backend_off.get_or_insert(d as usize);
                }
            }
        }

        let (inited_off, backend_off) = (inited_off?, backend_off?);
        (backend_off < inited_off && inited_off > 0).then_some((inited_off, backend_off))
    }

    pub(super) fn find_singleton(wrapper: usize, maps: &Maps<'_>) -> Result<usize> {
        let code = maps
            .region_of(wrapper)
            .ok_or_else(|| anyhow::anyhow!("__system_property_find not mapped"))?;
        let mut buf = [0u8; 64];
        let mut len = 0;
        while len < buf.len() && maps.readable(wrapper + len, 1) {
            buf[len] = unsafe { read_u8(wrapper + len) };
            len += 1;
        }
        for i in 0..len {
            if let Some(target) = decode_rip_lea(&buf[i..len], wrapper + i)
                && is_valid_singleton(target, code, maps)
            {
                return Ok(target);
            }
        }
        bail!("no usable RIP-relative LEA target in __system_property_find")
    }

    pub(super) fn find_tail_call(wrapper: usize, maps: &Maps<'_>) -> Option<usize> {
        let code = maps.region_of(wrapper)?;
        let mut buf = [0u8; 48];
        let mut len = 0;
        while len < buf.len() && maps.readable(wrapper + len, 1) {
            buf[len] = unsafe { read_u8(wrapper + len) };
            len += 1;
        }
        for i in 0..len {
            if let Some(target) = decode_jmp(&buf[i..len], wrapper + i)
                && let Some(r) = maps.region_of(target)
                && r.exec()
                && r.same_file(code)
            {
                return Some(target);
            }
        }
        None
    }

    pub(super) fn decode_find_layout(find_fn: usize, maps: &Maps<'_>) -> Option<(usize, usize)> {
        let mut buf = [0u8; 48];
        let mut len = 0;
        while len < buf.len() && maps.readable(find_fn + len, 1) {
            buf[len] = unsafe { read_u8(find_fn + len) };
            len += 1;
        }
        decode_find_layout_bytes(&buf[..len])
    }
}

// ARMv7 Decoder (Thumb-2 & ARM-32)

#[allow(dead_code)]
mod arm32 {
    use super::*;

    #[inline]
    pub(super) fn is_thumb32(hw1: u16) -> bool {
        (hw1 & 0xf800) >= 0xe800
    }

    /// Thumb-2 T4 unconditional `B.W` target (returns Thumb address with bit 0 set).
    pub(super) fn decode_thumb_bw(hw1: u16, hw2: u16, pc: usize) -> Option<usize> {
        if (hw1 & 0xf800) != 0xf000 || (hw2 & 0xd000) != 0x9000 {
            return None;
        }
        let s = ((hw1 >> 10) & 1) as u32;
        let j1 = ((hw2 >> 13) & 1) as u32;
        let j2 = ((hw2 >> 11) & 1) as u32;
        let i1 = (!(j1 ^ s)) & 1;
        let i2 = (!(j2 ^ s)) & 1;
        let imm10 = (hw1 & 0x3ff) as u32;
        let imm11 = (hw2 & 0x7ff) as u32;
        let raw = (s << 24) | (i1 << 23) | (i2 << 22) | (imm10 << 12) | (imm11 << 1);
        let signed = ((raw as i32) << 7) >> 7;
        Some(pc.wrapping_add(4).wrapping_add(signed as isize as usize) | 1)
    }

    /// Thumb-2 T3 `MOVW` / T1 `MOVT`: returns `(is_movt, rd, imm16)`.
    pub(super) fn decode_thumb_movw_movt(hw1: u16, hw2: u16) -> Option<(bool, usize, u16)> {
        if (hw2 & 0x8000) != 0 {
            return None;
        }
        let is_movt = match hw1 & 0xfbf0 {
            0xf240 => false,
            0xf2c0 => true,
            _ => return None,
        };
        let imm4 = hw1 & 0xf;
        let i = (hw1 >> 10) & 1;
        let imm3 = (hw2 >> 12) & 7;
        let rd = ((hw2 >> 8) & 0xf) as usize;
        let imm8 = hw2 & 0xff;
        let imm16 = (imm4 << 12) | (i << 11) | (imm3 << 8) | imm8;
        Some((is_movt, rd, imm16))
    }

    /// ARM-32 unconditional `B` target.
    pub(super) fn decode_arm_b(insn: u32, pc: usize) -> Option<usize> {
        if (insn & 0xff00_0000) != 0xea00_0000 {
            return None;
        }
        let imm = (((insn & 0x00ff_ffff) as i32) << 8) >> 8;
        Some(pc.wrapping_add(8).wrapping_add((imm as isize * 4) as usize))
    }

    pub(super) fn find_singleton(wrapper: usize, maps: &Maps<'_>) -> Result<usize> {
        let thumb = (wrapper & 1) != 0;
        let entry = wrapper & !1;
        let code = maps
            .region_of(entry)
            .ok_or_else(|| anyhow::anyhow!("__system_property_find not mapped"))?;

        if thumb {
            find_singleton_thumb(entry, code, maps)
        } else {
            find_singleton_arm(entry, code, maps)
        }
    }

    fn find_singleton_thumb(entry: usize, code: &Region<'_>, maps: &Maps<'_>) -> Result<usize> {
        let mut reg_val: [Option<u32>; 16] = [None; 16];
        let mut pc = entry;
        let end = entry + 64;

        while pc < end && maps.readable(pc, 2) {
            let hw1 = unsafe { read_u16(pc) };
            if is_thumb32(hw1) {
                if !maps.readable(pc, 4) {
                    break;
                }
                let hw2 = unsafe { read_u16(pc + 2) };
                // LDR.W rt, [pc, ±imm12]
                if (hw1 & 0xff7f) == 0xf85f {
                    let rt = ((hw2 >> 12) & 0xf) as usize;
                    let imm12 = (hw2 & 0xfff) as usize;
                    let u = ((hw1 >> 7) & 1) != 0;
                    let base = (pc + 4) & !3;
                    let pool = if u {
                        base.wrapping_add(imm12)
                    } else {
                        base.wrapping_sub(imm12)
                    };
                    if maps.readable(pool, 4) {
                        reg_val[rt] = Some(unsafe { read_u32(pool) });
                    }
                } else if let Some((is_movt, rd, imm16)) = decode_thumb_movw_movt(hw1, hw2) {
                    if is_movt {
                        if let Some(low) = reg_val[rd] {
                            reg_val[rd] = Some((low & 0xffff) | ((imm16 as u32) << 16));
                        }
                    } else {
                        reg_val[rd] = Some(imm16 as u32);
                    }
                }
                pc += 4;
            } else {
                // T1 LDR rt, [pc, #imm8*4]
                if (hw1 & 0xf800) == 0x4800 {
                    let rt = ((hw1 >> 8) & 7) as usize;
                    let imm = ((hw1 & 0xff) as usize) << 2;
                    let pool = ((pc + 4) & !3).wrapping_add(imm);
                    if maps.readable(pool, 4) {
                        reg_val[rt] = Some(unsafe { read_u32(pool) });
                    }
                } else if (hw1 & 0xff78) == 0x4478 {
                    // T2 ADD rd, pc
                    let rd = (((hw1 >> 4) & 8) | (hw1 & 7)) as usize;
                    if let Some(val) = reg_val[rd] {
                        let target = (val as usize).wrapping_add(pc + 4);
                        if is_valid_singleton(target, code, maps) {
                            return Ok(target);
                        }
                    }
                }
                pc += 2;
            }
        }
        bail!("no usable Thumb-2 PC-relative target in __system_property_find")
    }

    fn find_singleton_arm(entry: usize, code: &Region<'_>, maps: &Maps<'_>) -> Result<usize> {
        let mut reg_val: [Option<u32>; 16] = [None; 16];
        for i in 0..16 {
            let pc = entry + i * 4;
            if !maps.readable(pc, 4) {
                break;
            }
            let insn = unsafe { read_u32(pc) };
            // LDR rt, [pc, ±imm12]
            if (insn & 0x0f7f_0000) == 0x051f_0000 {
                let rt = ((insn >> 12) & 0xf) as usize;
                let imm12 = (insn & 0xfff) as usize;
                let u = ((insn >> 23) & 1) != 0;
                let pool = if u {
                    (pc + 8).wrapping_add(imm12)
                } else {
                    (pc + 8).wrapping_sub(imm12)
                };
                if maps.readable(pool, 4) {
                    reg_val[rt] = Some(unsafe { read_u32(pool) });
                }
            } else if (insn & 0x0ff0_0000) == 0x0300_0000 {
                // MOVW rd, #imm16
                let rd = ((insn >> 12) & 0xf) as usize;
                let imm16 = (((insn >> 16) & 0xf) << 12) | (insn & 0xfff);
                reg_val[rd] = Some(imm16);
            } else if (insn & 0x0ff0_0000) == 0x0340_0000 {
                // MOVT rd, #imm16
                let rd = ((insn >> 12) & 0xf) as usize;
                let imm16 = (((insn >> 16) & 0xf) << 12) | (insn & 0xfff);
                if let Some(low) = reg_val[rd] {
                    reg_val[rd] = Some((low & 0xffff) | (imm16 << 16));
                }
            } else if (insn & 0x0fff_0ff0) == 0x008f_0000 {
                // ADD rd, pc, rm
                let rm = (insn & 0xf) as usize;
                if let Some(val) = reg_val[rm] {
                    let target = (val as usize).wrapping_add(pc + 8);
                    if is_valid_singleton(target, code, maps) {
                        return Ok(target);
                    }
                }
            } else if (insn & 0x0ff0_0fff) == 0x0080_000f {
                // ADD rd, rn, pc
                let rn = ((insn >> 16) & 0xf) as usize;
                if let Some(val) = reg_val[rn] {
                    let target = (val as usize).wrapping_add(pc + 8);
                    if is_valid_singleton(target, code, maps) {
                        return Ok(target);
                    }
                }
            }
        }
        bail!("no usable ARM-32 PC-relative target in __system_property_find")
    }

    pub(super) fn find_tail_call(wrapper: usize, maps: &Maps<'_>) -> Option<usize> {
        let thumb = (wrapper & 1) != 0;
        let entry = wrapper & !1;
        let code = maps.region_of(entry)?;

        if thumb {
            let mut pc = entry;
            while pc < entry + 48 && maps.readable(pc, 2) {
                let hw1 = unsafe { read_u16(pc) };
                if is_thumb32(hw1) {
                    if !maps.readable(pc, 4) {
                        break;
                    }
                    let hw2 = unsafe { read_u16(pc + 2) };
                    if let Some(target) = decode_thumb_bw(hw1, hw2, pc)
                        && let Some(r) = maps.region_of(target & !1)
                        && r.exec()
                        && r.same_file(code)
                    {
                        return Some(target);
                    }
                    pc += 4;
                } else {
                    pc += 2;
                }
            }
            None
        } else {
            for i in 0..16 {
                let pc = entry + i * 4;
                if !maps.readable(pc, 4) {
                    break;
                }
                let insn = unsafe { read_u32(pc) };
                if let Some(target) = decode_arm_b(insn, pc)
                    && let Some(r) = maps.region_of(target)
                    && r.exec()
                    && r.same_file(code)
                {
                    return Some(target);
                }
            }
            None
        }
    }

    pub(super) fn decode_find_layout(find_fn: usize, maps: &Maps<'_>) -> Option<(usize, usize)> {
        let thumb = (find_fn & 1) != 0;
        let entry = find_fn & !1;
        let mut inited_off = None;
        let mut backend_off = None;

        if thumb {
            let mut pc = entry;
            while pc < entry + 48 && maps.readable(pc, 2) {
                let hw1 = unsafe { read_u16(pc) };
                if is_thumb32(hw1) {
                    if !maps.readable(pc, 4) {
                        break;
                    }
                    let hw2 = unsafe { read_u16(pc + 2) };
                    if hw1 == 0xf890 {
                        // LDRB.W rt, [r0, #imm12]
                        inited_off.get_or_insert((hw2 & 0xfff) as usize);
                    } else if hw1 == 0xf8d0 {
                        // LDR.W rt, [r0, #imm12]
                        backend_off.get_or_insert((hw2 & 0xfff) as usize);
                    }
                    pc += 4;
                } else {
                    pc += 2;
                }
            }
        } else {
            for i in 0..16 {
                let pc = entry + i * 4;
                if !maps.readable(pc, 4) {
                    break;
                }
                let insn = unsafe { read_u32(pc) };
                if (insn & 0x0fff_0000) == 0x05d0_0000 {
                    // LDRB rt, [r0, #imm12]
                    inited_off.get_or_insert((insn & 0xfff) as usize);
                } else if (insn & 0x0fff_0000) == 0x0590_0000 {
                    // LDR rt, [r0, #imm12]
                    backend_off.get_or_insert((insn & 0xfff) as usize);
                }
            }
        }

        let (inited_off, backend_off) = (inited_off?, backend_off?);
        (backend_off < inited_off && inited_off > 0).then_some((inited_off, backend_off))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aarch64_decoders_match_real_ndk_disassembly() {
        // adr x0, 0x88e0 at pc=0x668
        assert_eq!(aarch64::decode_adr(0x1004_13c0, 0x668), Some(0x88e0));
        // adrp x0, 0x4000 at pc=0x6a4 (0x90000030 -> rd=16, page=0x4000)
        assert_eq!(aarch64::decode_adrp(0x9000_0030, 0x6a4), Some((16, 0x4000)));
        // add x16, x16, #0x8b8 (0x9122e210)
        assert_eq!(aarch64::decode_add_imm64(0x9122_e210), Some((16, 16, 0x8b8)));
        // b 0x620 at pc=0x61c
        assert_eq!(aarch64::decode_b(0x1400_0001, 0x61c), Some(0x620));
        // ldrb w8, [x0, #0x488] (0x39522008) & ldr x0, [x0, #0x480] (0xf9424000)
        assert_eq!(aarch64::decode_ldst_imm(0x3952_2008), Some((0, 1, 0x488, 0, 8)));
        assert_eq!(aarch64::decode_ldst_imm(0xf942_4000), Some((3, 1, 0x90, 0, 0)));
    }

    #[test]
    fn x86_64_decoders_match_real_ndk_disassembly() {
        // 623: 48 8d 3d 3e 82 00 00  leaq 0x823e(%rip), %rdi # 0x8868
        let lea = [0x48, 0x8d, 0x3d, 0x3e, 0x82, 0x00, 0x00];
        assert_eq!(x86_64::decode_rip_lea(&lea, 0x623), Some(0x8868));
        // 62a: e9 01 00 00 00        jmp 0x630
        let jmp = [0xe9, 0x01, 0x00, 0x00, 0x00];
        assert_eq!(x86_64::decode_jmp(&jmp, 0x62a), Some(0x630));
        // SystemProperties::Find prologue from NDK clang++ -O2
        let find_code = [
            0x80, 0xbf, 0x88, 0x04, 0x00, 0x00, 0x01, // cmpb $1, 0x488(%rdi)
            0x75, 0x10, // jne +0x10
            0x48, 0x8b, 0xbf, 0x80, 0x04, 0x00, 0x00, // movq 0x480(%rdi), %rdi
        ];
        assert_eq!(
            x86_64::decode_find_layout_bytes(&find_code),
            Some((0x488, 0x480))
        );
    }

    #[test]
    fn arm32_decoders_match_real_ndk_disassembly() {
        // Thumb-2: 3fa: f000 b803  b.w 0x404 (returns 0x405 with Thumb bit)
        assert_eq!(arm32::decode_thumb_bw(0xf000, 0xb803, 0x3fa), Some(0x405));
        // ARM-32: 404: ea000000  b 0x40c
        assert_eq!(arm32::decode_arm_b(0xea00_0000, 0x404), Some(0x40c));
        // Thumb-2 MOVW r0, #0x1234 -> imm4=1, i=0, imm3=2, rd=0, imm8=0x34 -> hw1=0xf241, hw2=0x2034
        assert_eq!(
            arm32::decode_thumb_movw_movt(0xf241, 0x2034),
            Some((false, 0, 0x1234))
        );
    }
}
