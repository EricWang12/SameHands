//! The Windows `Scancode Map` value (design §4.7.1): pure encode/decode.
//!
//! Layout: 8 zero header bytes, a little-endian DWORD count (mappings + terminator), one DWORD
//! per mapping (new scan in the low word, original scan in the high word; E0 keys as 0xE0xx),
//! and a zero terminator.

use samehands_core::Key;

/// One mapping: physical (original) scan -> new scan (0 = disabled).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct MapEntry {
    pub from: u16,
    pub to: u16,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ScancodeMap {
    pub entries: Vec<MapEntry>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DecodeError {
    TooShort,
    BadHeader,
    BadCount,
    MissingTerminator,
}

impl ScancodeMap {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![0u8; 8];
        out.extend_from_slice(&((self.entries.len() as u32) + 1).to_le_bytes());
        for e in &self.entries {
            let dw = ((e.from as u32) << 16) | e.to as u32;
            out.extend_from_slice(&dw.to_le_bytes());
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<ScancodeMap, DecodeError> {
        if bytes.len() < 16 {
            return Err(DecodeError::TooShort);
        }
        if bytes[..8].iter().any(|b| *b != 0) {
            return Err(DecodeError::BadHeader);
        }
        let count = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if count == 0 || bytes.len() < 12 + count * 4 {
            return Err(DecodeError::BadCount);
        }
        let mut entries = Vec::with_capacity(count - 1);
        for i in 0..count - 1 {
            let o = 12 + i * 4;
            let dw = u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
            entries.push(MapEntry { from: (dw >> 16) as u16, to: dw as u16 });
        }
        let o = 12 + (count - 1) * 4;
        let term = u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        if term != 0 {
            return Err(DecodeError::MissingTerminator);
        }
        Ok(ScancodeMap { entries })
    }

    /// Hex as the docs print it: groups of 4 bytes.
    pub fn to_hex(&self) -> String {
        self.encode()
            .chunks(4)
            .map(|c| c.iter().map(|b| format!("{b:02X}")).collect::<String>())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// What physical key `k` produces under this map (None = disabled by a 00 00 entry).
    pub fn produces(&self, k: Key) -> Option<Key> {
        let scan = k.map_scan();
        if scan == 0 {
            return Some(k);
        }
        match self.entries.iter().find(|e| e.from == scan) {
            None => Some(k),
            Some(e) if e.to == 0 => None,
            Some(e) => Key::from_map_scan(e.to),
        }
    }

    /// The same mappings regardless of order.
    pub fn same_set(&self, other: &ScancodeMap) -> bool {
        let mut a = self.entries.clone();
        let mut b = other.entries.clone();
        a.sort();
        b.sort();
        a == b
    }

    pub fn describe_entry(e: &MapEntry) -> String {
        let name = |s: u16| {
            Key::from_map_scan(s).map(|k| k.code().to_string()).unwrap_or_else(|| format!("{s:#06x}"))
        };
        if e.to == 0 {
            format!("{} -> (disabled)", name(e.from))
        } else {
            format!("{} -> {}", name(e.from), name(e.to))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn appendix_a_bytes() {
        let m = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        assert_eq!(m.encode(), hex("00000000 00000000 02000000 1DE05BE0 00000000"));
        assert_eq!(ScancodeMap::decode(&m.encode()).unwrap(), m);
        let m3 = ScancodeMap {
            entries: vec![
                MapEntry { from: 0xE05B, to: 0xE01D },
                MapEntry { from: 0xE05C, to: 0xE01D },
                MapEntry { from: 0xE038, to: 0xE05B },
            ],
        };
        assert_eq!(m3.encode(), hex("00000000 00000000 04000000 1DE05BE0 1DE05CE0 5BE038E0 00000000"));
        let caps = ScancodeMap {
            entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }, MapEntry { from: 0x003A, to: 0xE05B }],
        };
        assert_eq!(caps.encode(), hex("00000000 00000000 03000000 1DE05BE0 5BE03A00 00000000"));
    }

    #[test]
    fn produces() {
        let m = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        assert_eq!(m.produces(Key::MetaLeft), Some(Key::ControlRight));
        assert_eq!(m.produces(Key::MetaRight), Some(Key::MetaRight));
    }

    #[test]
    fn decode_errors() {
        assert_eq!(ScancodeMap::decode(&[0; 4]), Err(DecodeError::TooShort));
        let mut b = ScancodeMap::default().encode();
        b[0] = 1;
        assert_eq!(ScancodeMap::decode(&b), Err(DecodeError::BadHeader));
    }
}
