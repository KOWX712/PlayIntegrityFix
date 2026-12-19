// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix)
// Binary layout and atomic protocol follow AOSP bionic `prop_area` and KernelSU2/ksu_props.

//! Safe live view over a bionic `prop_area` mapping (borrowed or owned anonymous).
//!
//! Unlike wrapping raw pointers in `memmap2::MmapMut` via `transmute`, `PropAreaView`
//! never owns or `munmap`s a borrowed bionic mapping on error or drop, and avoids
//! non-`#[repr(C)]` layout assumptions across 32-bit (`armeabi-v7a`) and 64-bit
//! (`arm64-v8a`, `x86_64`) targets.

use std::{
    cmp::Ordering as CmpOrdering,
    ffi::c_void,
    sync::atomic::{AtomicU32, Ordering, fence},
};

use anyhow::{Result, bail};
use rustix::mm::{MapFlags, ProtFlags, mmap_anonymous, munmap};

use crate::sys::futex_wake;

pub const PROP_AREA_MAGIC: u32 = 0x504f_5250; // "PROP"
pub const PROP_AREA_VERSION: u32 = 0xfc6e_d0ab;
pub const PROP_AREA_HEADER_SIZE: usize = 128;
pub const PROP_VALUE_MAX: usize = 92;

pub const PROP_INFO_LONG_FLAG: u32 = 1 << 16;

const PA_BYTES_USED_OFF: usize = 0;
const PA_SERIAL_OFF: usize = 4;
const PA_MAGIC_OFF: usize = 8;
const PA_VERSION_OFF: usize = 12;

const TRIE_HEADER_SIZE: u32 = 20;
const TRIE_PROP_OFF: u32 = 4;
const TRIE_LEFT_OFF: u32 = 8;
const TRIE_RIGHT_OFF: u32 = 12;
const TRIE_CHILDREN_OFF: u32 = 16;

const PROP_INFO_SIZE: u32 = 96;
const PROP_INFO_SERIAL_OFF: u32 = 0;
const PROP_INFO_VALUE_OFF: u32 = 4;
const LONG_LEGACY_ERROR_BUFFER_SIZE: usize = 56;
const PROP_INFO_LONG_OFFSET_OFF: u32 = PROP_INFO_VALUE_OFF + LONG_LEGACY_ERROR_BUFFER_SIZE as u32;
const LONG_LEGACY_ERROR: &[u8] = b"Must use __system_property_read_callback() to read";

const SERIAL_COUNTER_MASK: u32 = 0x00ff_ffff & !PROP_INFO_LONG_FLAG;
const SERIAL_LEN_MASK: u32 = 0xff00_0000;

/// Non-owning view over a memory-mapped bionic `prop_area`.
/// Dropping a `PropAreaView` NEVER unmaps the underlying memory.
pub struct PropAreaView {
    base: *mut u8,
    size: usize,
    data_size: u32,
}

impl PropAreaView {
    /// Validates the `prop_area` header at `[addr, addr + size)` and returns a view.
    ///
    /// # Safety
    /// `[addr, addr + size)` must be readable (and writable if mutating methods are called)
    /// for the entire lifetime of this `PropAreaView`.
    pub unsafe fn from_raw(addr: usize, size: usize) -> Result<Self> {
        if addr == 0 || size < PROP_AREA_HEADER_SIZE {
            bail!("prop_area too small or null ({addr:#x}, {size:#x})");
        }
        let data_size = u32::try_from(size - PROP_AREA_HEADER_SIZE)
            .map_err(|_| anyhow::anyhow!("prop_area size exceeds u32: {size:#x}"))?;
        let base = addr as *mut u8;
        let magic = unsafe { atomic_load_u32(base, PA_MAGIC_OFF, Ordering::Relaxed) };
        if magic != PROP_AREA_MAGIC {
            bail!("invalid prop_area magic {magic:#010x}");
        }
        let version = unsafe { atomic_load_u32(base, PA_VERSION_OFF, Ordering::Relaxed) };
        if version != PROP_AREA_VERSION {
            bail!("invalid prop_area version {version:#010x}");
        }
        Ok(Self {
            base,
            size,
            data_size,
        })
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn read_bytes_used(&self) -> u32 {
        unsafe { atomic_load_u32(self.base, PA_BYTES_USED_OFF, Ordering::Relaxed) }
    }

    fn write_bytes_used(&mut self, val: u32) {
        unsafe { atomic_store_u32(self.base, PA_BYTES_USED_OFF, val, Ordering::Relaxed) };
    }

    pub fn has_dirty_backup(&self) -> Result<bool> {
        let root_children = unsafe { self.load_trie_ptr(0, TRIE_CHILDREN_OFF) }?;
        if root_children == TRIE_HEADER_SIZE {
            return Ok(false);
        }
        if root_children == 0 {
            return Ok(self.read_bytes_used() == TRIE_HEADER_SIZE + PROP_VALUE_MAX as u32);
        }
        Ok(true)
    }

    /// Looks up `name` in the trie and returns its `prop_info` data-space offset if present.
    pub fn find(&self, name: &str) -> Result<Option<u32>> {
        let Some(node_off) = self.traverse_trie_ro(name.as_bytes())? else {
            return Ok(None);
        };
        let prop_off = unsafe { self.load_trie_ptr(node_off, TRIE_PROP_OFF) }?;
        Ok((prop_off != 0).then_some(prop_off))
    }

    /// Reads `prop_info::serial` atomically at `data_off`.
    pub fn read_serial(&self, data_off: u32) -> Result<u32> {
        let abs = self.checked_abs(data_off, 4)?;
        Ok(unsafe { atomic_load_u32(self.base, abs, Ordering::Relaxed) })
    }

    /// Bumps the global area serial and issues `futex_wake`.
    pub fn bump_area_serial_and_wake(&mut self) {
        unsafe {
            let old = atomic_load_u32(self.base, PA_SERIAL_OFF, Ordering::Relaxed);
            atomic_store_u32(
                self.base,
                PA_SERIAL_OFF,
                old.wrapping_add(1),
                Ordering::Release,
            );
            futex_wake(self.base.add(PA_SERIAL_OFF) as *const u32);
        }
    }

    /// Updates an existing `prop_info` at `data_off` using bionic's atomic serial protocol.
    /// Supports inline (`< 92B`) and long (`>= 92B`) values in all transitions.
    pub fn update(&mut self, data_off: u32, value: &str, serial_pa: &mut PropAreaView) -> Result<()> {
        let value_b = value.as_bytes();
        let serial_abs = self.checked_abs(data_off + PROP_INFO_SERIAL_OFF, PROP_INFO_SIZE)?;
        let old_serial = unsafe { atomic_load_u32(self.base, serial_abs, Ordering::Relaxed) };
        let is_long = value_b.len() >= PROP_VALUE_MAX;

        // Allocate long-value storage BEFORE marking dirty bit.
        let long_value_off = if is_long {
            self.allocate(value_b.len() + 1)?
        } else {
            0
        };

        let serial_dirty = old_serial | 1;
        unsafe { atomic_store_u32(self.base, serial_abs, serial_dirty, Ordering::Relaxed) };

        if is_long {
            let long_rel_off = long_value_off
                .checked_sub(data_off)
                .ok_or_else(|| anyhow::anyhow!("long value offset underflow"))?;
            self.write_bytes_data(long_value_off, value_b)?;
            self.write_byte_data(long_value_off + value_b.len() as u32, 0)?;

            let err_len = LONG_LEGACY_ERROR
                .len()
                .min(LONG_LEGACY_ERROR_BUFFER_SIZE - 1);
            self.write_bytes_data(data_off + PROP_INFO_VALUE_OFF, &LONG_LEGACY_ERROR[..err_len])?;
            self.write_byte_data(data_off + PROP_INFO_VALUE_OFF + err_len as u32, 0)?;
            self.write_u32_data(data_off + PROP_INFO_LONG_OFFSET_OFF, long_rel_off)?;
        } else {
            let val_off = data_off + PROP_INFO_VALUE_OFF;
            self.write_bytes_data(val_off, value_b)?;
            let tail_abs = self.checked_abs(val_off + value_b.len() as u32, (PROP_VALUE_MAX - value_b.len()) as u32)?;
            unsafe {
                std::ptr::write_bytes(self.base.add(tail_abs), 0, PROP_VALUE_MAX - value_b.len());
            }
        }

        let serial_len = if is_long {
            LONG_LEGACY_ERROR.len() as u32
        } else {
            value_b.len() as u32
        };

        fence(Ordering::Release);
        let visible = compose_visible_serial(serial_dirty, serial_len, is_long);
        unsafe {
            atomic_store_u32(self.base, serial_abs, visible, Ordering::Relaxed);
            futex_wake(self.base.add(serial_abs) as *const u32);
        }

        serial_pa.bump_area_serial_and_wake();

        // Restore original serial counter (leaving dirty bit clear) so read-only
        // property serial counters don't reveal modification.
        fence(Ordering::Release);
        let hidden = compose_hidden_serial(serial_dirty, serial_len, is_long);
        unsafe {
            atomic_store_u32(self.base, serial_abs, hidden, Ordering::Relaxed);
        }

        Ok(())
    }

    /// Inserts a new property into the trie (inline or long value).
    pub fn emplace(&mut self, name: &str, value: &[u8]) -> Result<()> {
        let name_b = name.as_bytes();
        let node_off = self.traverse_trie_alloc(name_b)?;
        let pi_off = if value.len() >= PROP_VALUE_MAX {
            self.new_prop_info_long(name_b, value)?
        } else {
            self.new_prop_info_inline(name_b, value)?
        };
        unsafe { self.store_trie_ptr(node_off, TRIE_PROP_OFF, pi_off) }?;
        Ok(())
    }

    fn allocate(&mut self, size: usize) -> Result<u32> {
        let aligned = (size + 3) & !3;
        let used = self.read_bytes_used() as usize;
        if used + aligned > self.data_size as usize {
            bail!("prop_area full (used={used}, req={aligned}, cap={})", self.data_size);
        }
        self.write_bytes_used((used + aligned) as u32);
        Ok(used as u32)
    }

    fn new_trie_node(&mut self, segment: &[u8]) -> Result<u32> {
        let total = TRIE_HEADER_SIZE as usize + segment.len() + 1;
        let off = self.allocate(total)?;
        self.write_u32_data(off, segment.len() as u32)?;
        self.write_u32_data(off + TRIE_PROP_OFF, 0)?;
        self.write_u32_data(off + TRIE_LEFT_OFF, 0)?;
        self.write_u32_data(off + TRIE_RIGHT_OFF, 0)?;
        self.write_u32_data(off + TRIE_CHILDREN_OFF, 0)?;
        self.write_bytes_data(off + TRIE_HEADER_SIZE, segment)?;
        self.write_byte_data(off + TRIE_HEADER_SIZE + segment.len() as u32, 0)?;
        Ok(off)
    }

    fn new_prop_info_inline(&mut self, name: &[u8], value: &[u8]) -> Result<u32> {
        let total = PROP_INFO_SIZE as usize + name.len() + 1;
        let off = self.allocate(total)?;
        self.write_bytes_data(off + PROP_INFO_VALUE_OFF, value)?;
        let tail_abs = self.checked_abs(
            off + PROP_INFO_VALUE_OFF + value.len() as u32,
            (PROP_VALUE_MAX - value.len()) as u32,
        )?;
        unsafe {
            std::ptr::write_bytes(self.base.add(tail_abs), 0, PROP_VALUE_MAX - value.len());
        }
        self.write_bytes_data(off + PROP_INFO_SIZE, name)?;
        self.write_byte_data(off + PROP_INFO_SIZE + name.len() as u32, 0)?;
        let serial = (value.len() as u32) << 24;
        let serial_abs = self.checked_abs(off + PROP_INFO_SERIAL_OFF, 4)?;
        unsafe { atomic_store_u32(self.base, serial_abs, serial, Ordering::Relaxed) };
        Ok(off)
    }

    fn new_prop_info_long(&mut self, name: &[u8], value: &[u8]) -> Result<u32> {
        let pi_off = self.allocate(PROP_INFO_SIZE as usize + name.len() + 1)?;
        let lv_off = self.allocate(value.len() + 1)?;
        let long_rel_off = lv_off - pi_off;

        let err_len = LONG_LEGACY_ERROR
            .len()
            .min(LONG_LEGACY_ERROR_BUFFER_SIZE - 1);
        self.write_bytes_data(pi_off + PROP_INFO_VALUE_OFF, &LONG_LEGACY_ERROR[..err_len])?;
        self.write_byte_data(pi_off + PROP_INFO_VALUE_OFF + err_len as u32, 0)?;
        self.write_u32_data(pi_off + PROP_INFO_LONG_OFFSET_OFF, long_rel_off)?;

        self.write_bytes_data(lv_off, value)?;
        self.write_byte_data(lv_off + value.len() as u32, 0)?;

        self.write_bytes_data(pi_off + PROP_INFO_SIZE, name)?;
        self.write_byte_data(pi_off + PROP_INFO_SIZE + name.len() as u32, 0)?;

        let serial = ((LONG_LEGACY_ERROR.len() as u32) << 24) | PROP_INFO_LONG_FLAG;
        let serial_abs = self.checked_abs(pi_off + PROP_INFO_SERIAL_OFF, 4)?;
        unsafe { atomic_store_u32(self.base, serial_abs, serial, Ordering::Relaxed) };
        Ok(pi_off)
    }

    fn traverse_trie_ro(&self, name: &[u8]) -> Result<Option<u32>> {
        let mut current = 0u32;
        let mut remaining = name;
        loop {
            let sep = remaining.iter().position(|&b| b == b'.');
            let substr = match sep {
                Some(idx) => &remaining[..idx],
                None => remaining,
            };
            if substr.is_empty() {
                bail!("invalid property name");
            }
            let children = unsafe { self.load_trie_ptr(current, TRIE_CHILDREN_OFF) }?;
            if children == 0 {
                return Ok(None);
            }
            let Some(next) = self.find_trie_node_ro(children, substr)? else {
                return Ok(None);
            };
            current = next;
            match sep {
                Some(idx) => remaining = &remaining[idx + 1..],
                None => return Ok(Some(current)),
            }
        }
    }

    fn find_trie_node_ro(&self, root: u32, key: &[u8]) -> Result<Option<u32>> {
        let mut current = root;
        let max_steps = (self.data_size / TRIE_HEADER_SIZE).max(1);
        for _ in 0..max_steps {
            let namelen = self.read_u32_data(current)?;
            let name_abs = self.checked_abs(current + TRIE_HEADER_SIZE, namelen)?;
            let cur_name =
                unsafe { std::slice::from_raw_parts(self.base.add(name_abs), namelen as usize) };
            match cmp_prop_name(key, cur_name) {
                CmpOrdering::Equal => return Ok(Some(current)),
                CmpOrdering::Less => {
                    let left = unsafe { self.load_trie_ptr(current, TRIE_LEFT_OFF) }?;
                    if left == 0 {
                        return Ok(None);
                    }
                    current = left;
                }
                CmpOrdering::Greater => {
                    let right = unsafe { self.load_trie_ptr(current, TRIE_RIGHT_OFF) }?;
                    if right == 0 {
                        return Ok(None);
                    }
                    current = right;
                }
            }
        }
        bail!("possible cycle in prop_area trie")
    }

    fn traverse_trie_alloc(&mut self, name: &[u8]) -> Result<u32> {
        let mut current = 0u32;
        let mut remaining = name;
        loop {
            let sep = remaining.iter().position(|&b| b == b'.');
            let substr = match sep {
                Some(idx) => &remaining[..idx],
                None => remaining,
            };
            if substr.is_empty() {
                bail!("invalid property name");
            }
            let children = unsafe { self.load_trie_ptr(current, TRIE_CHILDREN_OFF) }?;
            let root = if children != 0 {
                children
            } else {
                let new_off = self.new_trie_node(substr)?;
                unsafe { self.store_trie_ptr(current, TRIE_CHILDREN_OFF, new_off) }?;
                new_off
            };
            current = self.find_trie_node_alloc(root, substr)?;
            match sep {
                Some(idx) => remaining = &remaining[idx + 1..],
                None => return Ok(current),
            }
        }
    }

    fn find_trie_node_alloc(&mut self, root: u32, key: &[u8]) -> Result<u32> {
        let mut current = root;
        let max_steps = (self.data_size / TRIE_HEADER_SIZE).max(1);
        for _ in 0..max_steps {
            let namelen = self.read_u32_data(current)?;
            let name_abs = self.checked_abs(current + TRIE_HEADER_SIZE, namelen)?;
            let cur_name =
                unsafe { std::slice::from_raw_parts(self.base.add(name_abs), namelen as usize) };
            match cmp_prop_name(key, cur_name) {
                CmpOrdering::Equal => return Ok(current),
                CmpOrdering::Less => {
                    let left = unsafe { self.load_trie_ptr(current, TRIE_LEFT_OFF) }?;
                    if left != 0 {
                        current = left;
                    } else {
                        let new_off = self.new_trie_node(key)?;
                        unsafe { self.store_trie_ptr(current, TRIE_LEFT_OFF, new_off) }?;
                        return Ok(new_off);
                    }
                }
                CmpOrdering::Greater => {
                    let right = unsafe { self.load_trie_ptr(current, TRIE_RIGHT_OFF) }?;
                    if right != 0 {
                        current = right;
                    } else {
                        let new_off = self.new_trie_node(key)?;
                        unsafe { self.store_trie_ptr(current, TRIE_RIGHT_OFF, new_off) }?;
                        return Ok(new_off);
                    }
                }
            }
        }
        bail!("possible cycle in prop_area trie")
    }

    fn checked_abs(&self, data_off: u32, len: u32) -> Result<usize> {
        let abs = PROP_AREA_HEADER_SIZE
            .checked_add(data_off as usize)
            .ok_or_else(|| anyhow::anyhow!("prop_area offset overflow"))?;
        let end = abs
            .checked_add(len as usize)
            .ok_or_else(|| anyhow::anyhow!("prop_area end overflow"))?;
        if end > self.size {
            bail!("prop_area offset out of bounds: {data_off:#x}+{len:#x} > {:#x}", self.size);
        }
        Ok(abs)
    }

    unsafe fn load_trie_ptr(&self, node_off: u32, field_off: u32) -> Result<u32> {
        let abs = self.checked_abs(node_off + field_off, 4)?;
        Ok(unsafe { atomic_load_u32(self.base, abs, Ordering::Acquire) })
    }

    unsafe fn store_trie_ptr(&mut self, node_off: u32, field_off: u32, val: u32) -> Result<()> {
        let abs = self.checked_abs(node_off + field_off, 4)?;
        unsafe { atomic_store_u32(self.base, abs, val, Ordering::Release) };
        Ok(())
    }

    fn read_u32_data(&self, data_off: u32) -> Result<u32> {
        let abs = self.checked_abs(data_off, 4)?;
        Ok(unsafe { (self.base.add(abs) as *const u32).read_unaligned() })
    }

    fn write_u32_data(&mut self, data_off: u32, val: u32) -> Result<()> {
        let abs = self.checked_abs(data_off, 4)?;
        unsafe { (self.base.add(abs) as *mut u32).write_unaligned(val) };
        Ok(())
    }

    fn write_byte_data(&mut self, data_off: u32, byte: u8) -> Result<()> {
        let abs = self.checked_abs(data_off, 1)?;
        unsafe { *self.base.add(abs) = byte };
        Ok(())
    }

    fn write_bytes_data(&mut self, data_off: u32, src: &[u8]) -> Result<()> {
        let abs = self.checked_abs(data_off, src.len() as u32)?;
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), self.base.add(abs), src.len());
        }
        Ok(())
    }
}

/// Owned anonymous `prop_area` allocated via `MAP_PRIVATE | MAP_ANONYMOUS`.
/// Unmaps on drop unless explicitly leaked via [`Self::into_raw_leaked`].
pub struct AnonPropArea {
    view: PropAreaView,
}

impl AnonPropArea {
    /// Creates an initialized empty anonymous `prop_area` matching `size` and dirty-backup layout.
    pub fn new_empty(size: usize, has_dirty_backup: bool) -> Result<Self> {
        if size < PROP_AREA_HEADER_SIZE + TRIE_HEADER_SIZE as usize + PROP_VALUE_MAX {
            bail!("anonymous prop_area size too small: {size:#x}");
        }
        let ptr = unsafe {
            mmap_anonymous(
                std::ptr::null_mut(),
                size,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::PRIVATE,
            )
        }
        .map_err(|e| anyhow::anyhow!("mmap_anonymous failed: {e}"))?;

        let base = ptr.cast::<u8>();
        let init_used = if has_dirty_backup {
            TRIE_HEADER_SIZE + PROP_VALUE_MAX as u32
        } else {
            TRIE_HEADER_SIZE
        };
        unsafe {
            (base.add(PA_BYTES_USED_OFF) as *mut u32).write(init_used);
            (base.add(PA_MAGIC_OFF) as *mut u32).write(PROP_AREA_MAGIC);
            (base.add(PA_VERSION_OFF) as *mut u32).write(PROP_AREA_VERSION);
        }

        let view = match unsafe { PropAreaView::from_raw(ptr as usize, size) } {
            Ok(v) => v,
            Err(e) => {
                let _ = unsafe { munmap(ptr, size) };
                return Err(e);
            }
        };
        Ok(Self { view })
    }

    pub fn new_like(template: &PropAreaView) -> Result<Self> {
        Self::new_empty(template.size(), template.has_dirty_backup()?)
    }

    pub fn start(&self) -> usize {
        self.view.base as usize
    }

    pub fn size(&self) -> usize {
        self.view.size
    }

    pub fn view_mut(&mut self) -> &mut PropAreaView {
        &mut self.view
    }

    /// Leaks the anonymous mapping so bionic's `ContextNode` can safely hold it
    /// for the rest of the process lifetime.
    pub fn into_raw_leaked(self) -> (usize, usize) {
        let start = self.start();
        let size = self.size();
        std::mem::forget(self);
        (start, size)
    }
}

impl Drop for AnonPropArea {
    fn drop(&mut self) {
        let _ = unsafe { munmap(self.view.base.cast::<c_void>(), self.view.size) };
    }
}

fn compose_visible_serial(serial_dirty: u32, serial_len: u32, is_long: bool) -> u32 {
    let mut s = (serial_len << 24) & SERIAL_LEN_MASK;
    if is_long {
        s |= PROP_INFO_LONG_FLAG;
    }
    s | (serial_dirty.wrapping_add(1) & SERIAL_COUNTER_MASK)
}

fn compose_hidden_serial(serial_dirty: u32, serial_len: u32, is_long: bool) -> u32 {
    let mut s = (serial_len << 24) & SERIAL_LEN_MASK;
    if is_long {
        s |= PROP_INFO_LONG_FLAG;
    }
    s | ((serial_dirty & !1u32) & SERIAL_COUNTER_MASK)
}

#[inline]
unsafe fn atomic_load_u32(base: *const u8, abs_off: usize, order: Ordering) -> u32 {
    let ptr = unsafe { base.add(abs_off) as *const AtomicU32 };
    unsafe { (*ptr).load(order) }
}

#[inline]
unsafe fn atomic_store_u32(base: *mut u8, abs_off: usize, val: u32, order: Ordering) {
    let ptr = unsafe { base.add(abs_off) as *mut AtomicU32 };
    unsafe { (*ptr).store(val, order) };
}

fn cmp_prop_name(a: &[u8], b: &[u8]) -> CmpOrdering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_value_from(area: &PropAreaView, key: &str) -> String {
        let off = area.find(key).unwrap().unwrap();
        let serial = area.read_serial(off).unwrap();
        if (serial & PROP_INFO_LONG_FLAG) != 0 {
            let rel = area.read_u32_data(off + PROP_INFO_LONG_OFFSET_OFF).unwrap();
            let abs = PROP_AREA_HEADER_SIZE + (off + rel) as usize;
            let slice = unsafe { std::slice::from_raw_parts(area.base.add(abs), area.size - abs) };
            let end = slice.iter().position(|&b| b == 0).unwrap();
            String::from_utf8(slice[..end].to_vec()).unwrap()
        } else {
            let len = (serial >> 24) as usize;
            let abs = PROP_AREA_HEADER_SIZE + (off + PROP_INFO_VALUE_OFF) as usize;
            let slice = unsafe { std::slice::from_raw_parts(area.base.add(abs), len) };
            String::from_utf8(slice.to_vec()).unwrap()
        }
    }

    #[test]
    fn inline_long_transitions_and_hidden_serial() {
        let mut area = AnonPropArea::new_empty(16384, true).unwrap();
        let mut serial = AnonPropArea::new_empty(4096, false).unwrap();

        area.view_mut()
            .emplace("ro.product.model", b"Pixel 7")
            .unwrap();
        assert_eq!(read_value_from(area.view_mut(), "ro.product.model"), "Pixel 7");

        let off = area.view_mut().find("ro.product.model").unwrap().unwrap();
        let before_counter = area.view_mut().read_serial(off).unwrap() & SERIAL_COUNTER_MASK;

        // Inline -> inline update preserves counter
        area.view_mut()
            .update(off, "Pixel 8 Pro", serial.view_mut())
            .unwrap();
        assert_eq!(
            read_value_from(area.view_mut(), "ro.product.model"),
            "Pixel 8 Pro"
        );
        let after_counter = area.view_mut().read_serial(off).unwrap() & SERIAL_COUNTER_MASK;
        assert_eq!(before_counter, after_counter);

        // Inline -> long
        let long_val = "x".repeat(PROP_VALUE_MAX + 12);
        area.view_mut()
            .update(off, &long_val, serial.view_mut())
            .unwrap();
        assert_ne!(
            area.view_mut().read_serial(off).unwrap() & PROP_INFO_LONG_FLAG,
            0
        );
        assert_eq!(read_value_from(area.view_mut(), "ro.product.model"), long_val);

        // Long -> inline
        area.view_mut()
            .update(off, "Pixel 9", serial.view_mut())
            .unwrap();
        assert_eq!(
            area.view_mut().read_serial(off).unwrap() & PROP_INFO_LONG_FLAG,
            0
        );
        assert_eq!(read_value_from(area.view_mut(), "ro.product.model"), "Pixel 9");
    }
}
