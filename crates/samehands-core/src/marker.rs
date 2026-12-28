//! The marker carried in `dwExtraInfo` of every injected event (design §4.12).
//!
//! ```text
//! bits 63..48  0x4B55 (fixed tag)
//! bits 47..40  flags: REINJECT=0x01 MASK=0x02 RECOVERY=0x04 NOSEQ=0x08
//! bits 39..32  instance nonce (random per worker start, never 0; supervisor recovery uses 0)
//! bits 31..0   sequence number (wrapping)
//! ```
//!
//! [`E2E_TAG`] is a separate, test-only value used by the sandbox end-to-end tests. It is not a
//! marker.

pub const TAG: u64 = 0x4B55;

/// Test-only (sandbox end-to-end tests): the exact `dwExtraInfo` the end-to-end driver
/// (`samehands-e2e`) puts on the input it injects to stand in for the physical keyboard.
///
/// Only `samehandsd --e2e-input` reads it, and only a daemon built with the test-only cargo feature
/// `e2e` of `samehands-daemon` accepts that flag. Such a daemon treats events carrying exactly this
/// value as physical input. Every other daemon, and every other value, treats them as another
/// tool's injected input, which passes untranslated.
///
/// The value is the ASCII bytes `kue2etag`. Its top 16 bits are 0x6B75, not [`TAG`], so it never
/// decodes as a [`Marker`] and Same Hands never produces it. Only exact equality counts
/// ([`is_e2e_tag`]): nothing is decoded from it.
pub const E2E_TAG: u64 = 0x6B75_6532_6574_6167;

/// True only for exactly [`E2E_TAG`]. Every Same Hands [`Marker`] and every other value is false.
#[inline]
pub const fn is_e2e_tag(extra: u64) -> bool {
    extra == E2E_TAG
}

pub mod flags {
    pub const REINJECT: u8 = 0x01;
    pub const MASK: u8 = 0x02;
    pub const RECOVERY: u8 = 0x04;
    /// Injected outside the hook thread's sequence (action thread); never advances the echo barrier.
    pub const NOSEQ: u8 = 0x08;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Marker {
    pub flags: u8,
    pub nonce: u8,
    pub seq: u32,
}

impl Marker {
    #[inline]
    pub const fn encode(self) -> u64 {
        (TAG << 48) | ((self.flags as u64) << 40) | ((self.nonce as u64) << 32) | self.seq as u64
    }

    /// Decode a `dwExtraInfo` value; `None` unless the top 16 bits are our tag.
    #[inline]
    pub const fn decode(extra: u64) -> Option<Marker> {
        if extra >> 48 != TAG {
            return None;
        }
        Some(Marker { flags: (extra >> 40) as u8, nonce: (extra >> 32) as u8, seq: extra as u32 })
    }

    /// Sequence numbers whose low 32 bits look like the pen/touch signature (0xFF5157xx) are skipped
    /// so mouse ops never collide with it (M3); harmless for keys.
    #[inline]
    pub const fn is_reserved_seq(seq: u32) -> bool {
        seq & 0xFFFF_FF00 == 0xFF51_5700
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn round_trip(flags in any::<u8>(), nonce in any::<u8>(), seq in any::<u32>()) {
            let m = Marker { flags, nonce, seq };
            prop_assert_eq!(Marker::decode(m.encode()), Some(m));
        }

        #[test]
        fn foreign_values_never_decode(extra in any::<u64>()) {
            prop_assume!(extra >> 48 != TAG);
            prop_assert_eq!(Marker::decode(extra), None);
        }

        #[test]
        fn e2e_tag_check_rejects_every_samehands_marker(flags in any::<u8>(), nonce in any::<u8>(), seq in any::<u32>()) {
            let encoded = Marker { flags, nonce, seq }.encode();
            prop_assert!(!is_e2e_tag(encoded));
        }

        #[test]
        fn e2e_tag_check_rejects_arbitrary_extra_info(extra in any::<u64>()) {
            prop_assume!(extra != E2E_TAG);
            prop_assert!(!is_e2e_tag(extra));
        }
    }

    #[test]
    fn e2e_tag_is_distinct_from_the_marker_layout() {
        assert!(is_e2e_tag(E2E_TAG));
        assert_eq!(Marker::decode(E2E_TAG), None, "the tag must never decode as a Same Hands marker");
        assert_ne!(E2E_TAG >> 48, TAG);
        assert_eq!(&E2E_TAG.to_be_bytes(), b"kue2etag");
        // The markers Same Hands itself injects: re-injections, masks, supervisor recovery, NOSEQ taps.
        for f in [0, flags::REINJECT, flags::MASK, flags::RECOVERY, flags::NOSEQ] {
            for nonce in [0, 1, 0x7F, 0xFF] {
                for seq in [0, 1, 0xFF51_5700, u32::MAX] {
                    assert!(!is_e2e_tag(Marker { flags: f, nonce, seq }.encode()));
                }
            }
        }
        // Values other tools are known to put in dwExtraInfo, and near misses of the tag.
        for extra in [0, 1, 0x100, 0x101, 0xFF51_5700, 0xFFC3_D44F, 0xFFC3_D450, E2E_TAG - 1, E2E_TAG + 1] {
            assert!(!is_e2e_tag(extra), "{extra:#x}");
        }
        assert!(!is_e2e_tag(E2E_TAG & 0xFFFF_FFFF), "a 32-bit truncation is not the tag");
    }
}
