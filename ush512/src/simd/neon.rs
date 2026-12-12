//! aarch64 NEON (128 bit = 2 lanes of 64 bit). Apple M-series, AWS Graviton, etc.

use super::{Job, Lanes};
use std::arch::aarch64::*;

impl Lanes for uint64x2_t {
    const N: usize = 2;
    #[inline(always)]
    unsafe fn load(src: &[u64]) -> Self {
        assert!(src.len() >= 2);
        vld1q_u64(src.as_ptr())
    }
    #[inline(always)]
    unsafe fn store(self, dst: &mut [u64]) {
        assert!(dst.len() >= 2);
        vst1q_u64(dst.as_mut_ptr(), self)
    }
    #[inline(always)]
    unsafe fn splat(x: u64) -> Self {
        vdupq_n_u64(x)
    }
    #[inline(always)]
    unsafe fn add(self, o: Self) -> Self {
        vaddq_u64(self, o)
    }
    #[inline(always)]
    unsafe fn xor(self, o: Self) -> Self {
        veorq_u64(self, o)
    }
    #[inline(always)]
    unsafe fn rot32(self) -> Self {
        // swap the two 32-bit halves of each 64-bit lane
        vreinterpretq_u64_u32(vrev64q_u32(vreinterpretq_u32_u64(self)))
    }
    #[inline(always)]
    unsafe fn rot24(self) -> Self {
        // insert (x >> 24) into (x << 40)
        vsriq_n_u64::<24>(vshlq_n_u64::<40>(self), self)
    }
    #[inline(always)]
    unsafe fn rot16(self) -> Self {
        vsriq_n_u64::<16>(vshlq_n_u64::<48>(self), self)
    }
    #[inline(always)]
    unsafe fn rot63(self) -> Self {
        vsriq_n_u64::<63>(vshlq_n_u64::<1>(self), self)
    }
}

#[target_feature(enable = "neon")]
pub(super) unsafe fn compress_jobs(jobs: &[Job], out: &mut [[u64; 8]]) {
    super::generic::compress_jobs::<uint64x2_t>(jobs, out)
}
