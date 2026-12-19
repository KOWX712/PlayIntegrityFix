// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

//! Compact binary IPC protocol between Zygisk module and root companion.

use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

use crate::config::{PropOverride, ResolvedTarget};

pub const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
const MAX_ITEMS: usize = 4096;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    BootInit = 1,
    LookupTarget = 2,
}

impl Command {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::BootInit),
            2 => Some(Self::LookupTarget),
            _ => None,
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectResult {
    Failure = 0,
    Success = 1,
    Skipped = 2,
}

impl InjectResult {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Success,
            2 => Self::Skipped,
            _ => Self::Failure,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookupPayload {
    pub target: ResolvedTarget,
    pub dex_bytes: Vec<u8>,
}

pub fn configure_stream_timeouts(stream: &UnixStream) {
    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));
}

pub fn write_u8(w: &mut impl Write, v: u8) -> io::Result<()> {
    w.write_all(&[v])
}

pub fn read_u8(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

pub fn write_bool(w: &mut impl Write, v: bool) -> io::Result<()> {
    write_u8(w, u8::from(v))
}

pub fn read_bool(r: &mut impl Read) -> io::Result<bool> {
    Ok(read_u8(r)? != 0)
}

pub fn write_u32(w: &mut impl Write, v: u32) -> io::Result<()> {
    w.write_all(&v.to_le_bytes())
}

pub fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

pub fn write_bytes(w: &mut impl Write, data: &[u8]) -> io::Result<()> {
    let len = u32::try_from(data.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    write_u32(w, len)?;
    if !data.is_empty() {
        w.write_all(data)?;
    }
    Ok(())
}

pub fn read_bytes(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let len = read_u32(r)? as usize;
    if len > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds limit",
        ));
    }
    let mut buf = vec![0u8; len];
    if len > 0 {
        r.read_exact(&mut buf)?;
    }
    Ok(buf)
}

pub fn write_str(w: &mut impl Write, s: &str) -> io::Result<()> {
    write_bytes(w, s.as_bytes())
}

pub fn read_str(r: &mut impl Read) -> io::Result<String> {
    let bytes = read_bytes(r)?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write_payload(w: &mut impl Write, payload: &LookupPayload) -> io::Result<()> {
    let t = &payload.target;
    let flags = (u8::from(t.spoof_build))
        | (u8::from(t.spoof_prop) << 1)
        | (u8::from(t.spoof_provider) << 2)
        | (u8::from(t.spoof_signature) << 3);
    write_u8(w, flags)?;

    write_u32(w, t.build_fields.len() as u32)?;
    for (k, v) in &t.build_fields {
        write_str(w, k)?;
        write_str(w, v)?;
    }

    write_u32(w, t.props.len() as u32)?;
    for p in &t.props {
        write_str(w, &p.key)?;
        write_str(w, &p.value)?;
        write_bool(w, p.explicit)?;
    }

    write_bytes(w, &payload.dex_bytes)?;
    Ok(())
}

pub fn read_payload(r: &mut impl Read) -> io::Result<LookupPayload> {
    let flags = read_u8(r)?;
    let spoof_build = (flags & 1) != 0;
    let spoof_prop = (flags & 2) != 0;
    let spoof_provider = (flags & 4) != 0;
    let spoof_signature = (flags & 8) != 0;

    let build_count = read_u32(r)? as usize;
    if build_count > MAX_ITEMS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "too many build fields",
        ));
    }
    let mut build_fields = BTreeMap::new();
    for _ in 0..build_count {
        let k = read_str(r)?;
        let v = read_str(r)?;
        build_fields.insert(k, v);
    }

    let prop_count = read_u32(r)? as usize;
    if prop_count > MAX_ITEMS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "too many prop overrides",
        ));
    }
    let mut props = Vec::with_capacity(prop_count);
    for _ in 0..prop_count {
        let key = read_str(r)?;
        let value = read_str(r)?;
        let explicit = read_bool(r)?;
        props.push(PropOverride {
            key,
            value,
            explicit,
        });
    }

    let dex_bytes = read_bytes(r)?;
    Ok(LookupPayload {
        target: ResolvedTarget {
            spoof_build,
            spoof_prop,
            spoof_provider,
            spoof_signature,
            build_fields,
            props,
        },
        dex_bytes,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::config::PifConfig;

    #[test]
    fn payload_round_trip() {
        let cfg = PifConfig::parse(
            "FINGERPRINT=google/panther_beta/panther:CANARY/ZP11/123:user/release-keys\n\
             MODEL=Pixel 7\n\
             com.android.vending.BUILD=true\n\
             com.android.vending.PROP=true\n\
             com.android.vending.PROP.ro.debuggable=0\n",
        );
        let target = cfg.resolve_target("com.android.vending").unwrap();
        let original = LookupPayload {
            target,
            dex_bytes: vec![0x64, 0x65, 0x78, 0x0a],
        };

        let mut buf = Vec::new();
        write_payload(&mut buf, &original).unwrap();
        let decoded = read_payload(&mut Cursor::new(&buf)).unwrap();
        assert_eq!(original, decoded);
    }
}
