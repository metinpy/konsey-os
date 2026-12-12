//! `ics_info` — per-channel window/grouping configuration (ISO 14496-3
//! §4.4.2.1) and the derived short-window grouping.

#[allow(unused_imports)]
use alloc::vec::Vec;
#[allow(unused_imports)]
use alloc::vec;
#[cfg(test)]
use crate::{Error, Result};

#[cfg(test)]
use crate::bits::BitReader;
#[cfg(test)]
use crate::swb::swb_offsets;

/// AAC window sequence (transform block structure).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSequence {
    OnlyLong,
    LongStart,
    EightShort,
    LongStop,
}

impl WindowSequence {
    #[cfg(test)]
    fn from_bits(v: u32) -> Self {
        match v {
            0 => Self::OnlyLong,
            1 => Self::LongStart,
            2 => Self::EightShort,
            _ => Self::LongStop,
        }
    }

    pub fn is_short(self) -> bool {
        self == Self::EightShort
    }

    /// The 2-bit window-sequence code (the encode side of `from_bits`).
    pub fn to_bits(self) -> u32 {
        match self {
            Self::OnlyLong => 0,
            Self::LongStart => 1,
            Self::EightShort => 2,
            Self::LongStop => 3,
        }
    }
}

/// Parsed `ics_info` plus the derived grouping for this channel.
#[derive(Debug, Clone)]
pub struct IcsInfo {
    pub window_sequence: WindowSequence,
    /// Window shape for this block: false = sine, true = KBD.
    pub window_shape_kbd: bool,
    pub max_sfb: u8,
    /// Number of transform windows (8 for `EIGHT_SHORT`, else 1).
    pub num_windows: usize,
    /// Number of window groups.
    pub num_window_groups: usize,
    /// Windows per group (`num_window_groups` entries summing to `num_windows`).
    pub window_group_length: Vec<u8>,
    /// Number of scalefactor bands per window for this block type.
    pub num_swb: usize,
}

/// Parse `ics_info` from the bitstream for sampling-frequency index `fs_index`.
#[cfg(test)]
pub fn parse_ics_info(r: &mut BitReader, fs_index: u8) -> Result<IcsInfo> {
    let _ics_reserved = r.read_bit()?;
    let window_sequence = WindowSequence::from_bits(r.read_bits(2)?);
    let window_shape_kbd = r.read_bool()?;

    let (max_sfb, scale_factor_grouping) = if window_sequence.is_short() {
        let max_sfb = r.read_u8(4)?;
        let sfg = r.read_bits(7)?;
        (max_sfb, Some(sfg))
    } else {
        let max_sfb = r.read_u8(6)?;
        let predictor_data_present = r.read_bool()?;
        if predictor_data_present {
            // AAC-LC has no prediction; a set bit means a non-LC stream.
            return Err(Error::unsupported(
                "aac: predictor_data_present (non-LC profile) not supported",
            ));
        }
        (max_sfb, None)
    };

    let (num_windows, num_window_groups, window_group_length) = match scale_factor_grouping {
        Some(sfg) => {
            // Each of the 7 grouping bits (MSB first) ties window i+1 to the
            // current group (1) or starts a new one (0).
            let mut groups = vec![1u8];
            for i in 0..7 {
                if (sfg >> (6 - i)) & 1 == 1 {
                    // Cannot fail: `groups` starts with one entry.
                    *groups.last_mut().unwrap() += 1;
                } else {
                    groups.push(1);
                }
            }
            (8, groups.len(), groups)
        }
        None => (1, 1, vec![1u8]),
    };

    let num_swb = swb_offsets(!window_sequence.is_short(), fs_index).len() - 1;

    Ok(IcsInfo {
        window_sequence,
        window_shape_kbd,
        max_sfb,
        num_windows,
        num_window_groups,
        window_group_length,
        num_swb,
    })
}

