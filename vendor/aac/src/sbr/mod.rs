//! **HE-AAC (SBR / PS)** — signalling, detection, and honest capability
//! reporting.
//!
//! HE-AAC v1 wraps an AAC-LC core with **SBR** (Spectral Band Replication): the
//! core codes the lower half of the spectrum at half the output rate, and SBR
//! reconstructs the top half from it plus a small parameter stream. HE-AAC v2
//! adds **PS** (Parametric Stereo), coding a mono core plus stereo parameters.
//!
//! This is what broadcast and low-bitrate streaming actually use, so a decoder
//! that mishandles it mishandles the majority of real AAC in the wild.
//!
//! # What is implemented
//!
//! The full reconstruction: signalling in
//! both explicit forms (hierarchical `audioObjectType` 5/29 and the `0x2B7`
//! backward-compatible sync extension) and implicitly (SBR found in the fill
//! elements); dual-rate and downsampled SBR; and HE-AAC v2 Parametric Stereo
//! with 10/20/34 bands and IPD/OPD. Verified sample-exact (≤1 LSB) against
//! FFmpeg and the ISO/IEC 14496-26 reference outputs.
//!
//! **Not reconstructed:** the *low-delay* SBR of ER AAC-ELD, which runs on a
//! different (complex low-delay) filterbank — the ELD core is decoded and
//! output at the core rate, and [`SbrSupport::CoreOnly`] says so.

pub(crate) mod dec;
pub(crate) mod ps;
mod qmf;
#[rustfmt::skip] // generated data
mod tables;

use crate::Result;

/// `audioObjectType` values that name an SBR-bearing configuration.
pub const AOT_SBR: u8 = 5;
/// AAC-LC — the core object type SBR wraps.
pub const AOT_AAC_LC: u8 = 2;
/// HE-AAC v2 (SBR + Parametric Stereo).
pub const AOT_PS: u8 = 29;

/// `syncExtensionType` marking backward-compatible SBR signalling.
#[cfg(test)]
const SYNC_EXT_SBR: u32 = 0x2B7;
/// `syncExtensionType` marking backward-compatible PS signalling.
#[cfg(test)]
const SYNC_EXT_PS: u32 = 0x548;

/// `extension_type` values inside a `fill_element` payload.
const EXT_SBR_DATA: u32 = 13;
const EXT_SBR_DATA_CRC: u32 = 14;

/// How much of an SBR stream this build reconstructs.
///
/// Returned rather than inferred so callers never have to guess, and so any
/// limitation is visible at the API surface instead of buried in a doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SbrSupport {
    /// No SBR signalled in the configuration (implicit SBR found in the
    /// stream is still decoded in full).
    NotPresent,
    /// SBR (and PS, when signalled) is fully reconstructed.
    Full,
    /// Low-delay SBR (ER AAC-ELD): the core is decoded and output at the core
    /// rate; the replicated high band is not reconstructed.
    CoreOnly,
}

/// HE-AAC parameters recovered from an `AudioSpecificConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SbrConfig {
    /// SBR is signalled in the config.
    pub sbr_present: bool,
    /// Parametric Stereo is signalled (HE-AAC v2).
    pub ps_present: bool,
    /// The **core** AAC sample rate — what the `raw_data_block`s are coded at.
    pub core_sample_rate: u32,
    /// The **output** sample rate after SBR, normally `2 x core_sample_rate`.
    pub output_sample_rate: u32,
    /// The core object type beneath the extension (2 for HE-AAC over AAC-LC).
    pub core_object_type: u8,
}

impl SbrConfig {
    /// What this build can do with the stream.
    #[must_use]
    pub fn support(&self) -> SbrSupport {
        match (self.sbr_present, self.core_object_type) {
            (false, _) => SbrSupport::NotPresent,
            (true, crate::config::aot::ER_AAC_ELD) => SbrSupport::CoreOnly,
            (true, _) => SbrSupport::Full,
        }
    }
}

/// Parse an `AudioSpecificConfig` for HE-AAC signalling (a view over
/// [`crate::config::parse`], which handles both explicit forms and the field
/// order: in the hierarchical AOT 5/29 form the FIRST rate is the core rate and
/// the extension rate follows `channelConfiguration`).
///
/// A stream with neither form yields `sbr_present = false`.
///
/// # Errors
///
/// Returns [`Error::InvalidData`] for a truncated or malformed config.
pub fn parse_sbr_config(data: &[u8]) -> Result<SbrConfig> {
    let c = crate::config::parse(data)?;
    Ok(SbrConfig {
        sbr_present: c.sbr,
        ps_present: c.ps,
        core_sample_rate: c.sample_rate,
        output_sample_rate: if c.sbr && c.object_type != crate::config::aot::ER_AAC_ELD {
            c.ext_sample_rate
        } else {
            c.sample_rate
        },
        core_object_type: c.object_type,
    })
}

/// Does this `fill_element` payload carry SBR data?
///
/// `payload` is the fill payload **after** the count field, and its first 4 bits
/// are the `extension_type`. Used for *implicit* SBR signalling, where nothing in
/// the config says SBR but the fill elements carry it anyway — a shape MPEG-TS
/// broadcast genuinely produces.
#[must_use]
pub fn fil_payload_is_sbr(payload: &[u8]) -> bool {
    if payload.is_empty() {
        return false;
    }
    let ext = u32::from(payload[0] >> 4);
    ext == EXT_SBR_DATA || ext == EXT_SBR_DATA_CRC
}

