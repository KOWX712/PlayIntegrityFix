// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Zero-copy `/proc/self/maps` parser.

pub const SELF_MAPS: &str = "/proc/self/maps";
pub const PROP_AREA_PREFIX: &str = "/dev/__properties__/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region<'a> {
    pub start: usize,
    pub end: usize,
    pub perms: [u8; 4],
    pub offset: u64,
    pub dev: &'a str,
    pub inode: u64,
    pub path: &'a str,
}

impl Region<'_> {
    pub fn readable(&self) -> bool {
        self.perms[0] == b'r'
    }

    pub fn writable(&self) -> bool {
        self.perms[1] == b'w'
    }

    pub fn exec(&self) -> bool {
        self.perms[2] == b'x'
    }

    pub fn size(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    pub fn contains(&self, addr: usize) -> bool {
        addr >= self.start && addr < self.end
    }

    pub fn same_file(&self, other: &Region<'_>) -> bool {
        self.inode != 0 && self.dev == other.dev && self.inode == other.inode
    }
}

pub fn parse_region(line: &str) -> Option<Region<'_>> {
    let (range, rest) = line.split_once(' ')?;
    let (start, end) = range.split_once('-')?;
    let (perms, rest) = rest.trim_start_matches(' ').split_once(' ')?;
    let (offset, rest) = rest.trim_start_matches(' ').split_once(' ')?;
    let (dev, rest) = rest.trim_start_matches(' ').split_once(' ')?;
    let rest = rest.trim_start_matches(' ');
    let (inode, path) = match rest.split_once(' ') {
        Some((inode, path)) => (inode, path.trim_start_matches(' ')),
        None => (rest, ""),
    };

    Some(Region {
        start: usize::from_str_radix(start, 16).ok()?,
        end: usize::from_str_radix(end, 16).ok()?,
        perms: perms.as_bytes().try_into().ok()?,
        offset: u64::from_str_radix(offset, 16).ok()?,
        dev,
        inode: inode.parse().ok()?,
        path: path.trim_end(),
    })
}

pub fn regions(text: &str) -> impl Iterator<Item = Region<'_>> {
    text.lines().filter_map(parse_region)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_and_anon_regions() {
        let r = parse_region(
            "7ee3200000-7ee3400000 r--p 00000000 fd:01 12345 /system/lib64/libc.so",
        )
        .unwrap();
        assert_eq!(r.start, 0x7ee3200000);
        assert_eq!(r.end, 0x7ee3400000);
        assert!(r.readable() && !r.writable() && !r.exec());
        assert_eq!(r.path, "/system/lib64/libc.so");

        let anon = parse_region(
            "12b00000-12c00000 rw-p 00000000 00:00 0  [anon:System property context nodes]",
        )
        .unwrap();
        assert!(anon.writable());
        assert_eq!(anon.path, "[anon:System property context nodes]");
    }

    #[test]
    fn parses_self_maps_in_order() {
        let text = std::fs::read_to_string(SELF_MAPS).unwrap();
        let list: Vec<_> = regions(&text).collect();
        assert!(list.len() > 5);
        for pair in list.windows(2) {
            assert!(pair[0].start <= pair[0].end);
            assert!(pair[1].start >= pair[0].end);
        }
    }
}
