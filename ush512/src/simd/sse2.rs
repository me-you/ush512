//! x86_64 SSE2 (128 bit = 2 lanes of 64 bit). Available on every x86_64 CPU.

use super::{Job, Lanes};
use std::arch::x86_64::*;

impl Lanes for __m128i {
    const N: usize = 2;
    #[inline(always)]
    unsafe fn load(src: &[u64]) -> Self {
        assert!(src.len() >= 2);
        // SAFETY: length checked; loadu needs no alignment
        _mm_loadu_si128(src.as_ptr() as *const __m128i)
    }
    #[inline(always)]
    unsafe fn store(self, dst: &mut [u64]) {
        assert!(dst.len() >= 2);
        _mm_storeu_si128(dst.as_mut_ptr() as *mut __m128i, self)
    }
    #[inline(always)]
    unsafe fn splat(x: u64) -> Self {
        _mm_set1_epi64x(x as i64)
    }
    #[inline(always)]
    unsafe fn add(self, o: Self) -> Self {
        _mm_add_epi64(self, o)
    }
    #[inline(always)]
    unsafe fn xor(self, o: Self) -> Self {
        _mm_xor_si128(self, o)
    }
    #[inline(always)]
    unsafe fn rot32(self) -> Self {
        // swap the upper and lower 32 bits of each 64-bit lane
        _mm_shuffle_epi32::<0b10_11_00_01>(self)
    }
    #[inline(always)]
    unsafe fn rot24(self) -> Self {
        _mm_or_si128(_mm_srli_epi64::<24>(self), _mm_slli_epi64::<40>(self))
    }
    #[inline(always)]
    unsafe fn rot16(self) -> Self {
        // shift by one 16-bit unit
        _mm_shufflehi_epi16::<0b00_11_10_01>(_mm_shufflelo_epi16::<0b00_11_10_01>(self))
    }
    #[inline(always)]
    unsafe fn rot63(self) -> Self {
        _mm_or_si128(_mm_srli_epi64::<63>(self), _mm_add_epi64(self, self))
    }
}

#[target_feature(enable = "sse2")]
pub(super) unsafe fn compress_jobs(jobs: &[Job], out: &mut [[u64; 8]]) {
    super::generic::compress_jobs::<__m128i>(jobs, out)
}
