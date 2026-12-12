//! x86_64 AVX-512F (512 bit = 8 lanes of 64 bit). 64-bit rotation is a single instruction.
//! Most Intel Xeon (Skylake-SP and later), AMD Zen 4 and later. Requires Rust 1.89 or later.

use super::{Job, Lanes};
use std::arch::x86_64::*;

impl Lanes for __m512i {
    const N: usize = 8;
    #[inline(always)]
    unsafe fn load(src: &[u64]) -> Self {
        assert!(src.len() >= 8);
        _mm512_loadu_si512(src.as_ptr() as *const _)
    }
    #[inline(always)]
    unsafe fn store(self, dst: &mut [u64]) {
        assert!(dst.len() >= 8);
        _mm512_storeu_si512(dst.as_mut_ptr() as *mut _, self)
    }
    #[inline(always)]
    unsafe fn splat(x: u64) -> Self {
        _mm512_set1_epi64(x as i64)
    }
    #[inline(always)]
    unsafe fn add(self, o: Self) -> Self {
        _mm512_add_epi64(self, o)
    }
    #[inline(always)]
    unsafe fn xor(self, o: Self) -> Self {
        _mm512_xor_si512(self, o)
    }
    #[inline(always)]
    unsafe fn rot32(self) -> Self {
        _mm512_ror_epi64::<32>(self)
    }
    #[inline(always)]
    unsafe fn rot24(self) -> Self {
        _mm512_ror_epi64::<24>(self)
    }
    #[inline(always)]
    unsafe fn rot16(self) -> Self {
        _mm512_ror_epi64::<16>(self)
    }
    #[inline(always)]
    unsafe fn rot63(self) -> Self {
        _mm512_ror_epi64::<63>(self)
    }
}

#[target_feature(enable = "avx512f")]
pub(super) unsafe fn compress_jobs(jobs: &[Job], out: &mut [[u64; 8]]) {
    super::generic::compress_jobs::<__m512i>(jobs, out)
}
