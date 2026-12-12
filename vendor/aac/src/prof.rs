//! Profil ölçer saplaması (asıl ölçer çıkarıldı).
#![allow(dead_code)]
#[derive(Clone, Copy)]
pub enum Stage { DecImdct, DecOutput, DecTools, DecIcs, DecSpectral, DecDequant, DecSbrAnalysis, DecSbrHf, DecPs, DecSbrSynthesis }
#[derive(Clone, Copy)]
pub enum Kernel { Fft, FmulWindow, QmfWindow }
#[derive(Clone, Copy)]
pub enum Counter { SlowTuples, SymTuples, EscTuples, ChannelFrames, ShortFrames, TnsChannels, Codewords, CodedCoeffs, ZeroCoeffs, PnsCoeffs }
pub struct Scope;
#[inline] pub fn scope(_: Stage) -> Scope { Scope }
#[inline] pub fn count(_: Kernel, _: bool, _: usize) {}
#[inline] pub fn bump(_: Counter, _: usize) {}
