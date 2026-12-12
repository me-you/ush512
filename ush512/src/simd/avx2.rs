//! x86_64 AVX2 (256 bit = 4 lanes of 64 bit). Intel Haswell (2013) and later, AMD Zen and later.

use super::{Job, Lanes};
use std::arch::x86_64::*;

impl Lanes for __m256i {
    const N: usize = 4;
    #[inline(always)]
    unsafe fn load(src: &[u64]) -> Self {
        assert!(src.len() >= 4);
        _mm256_loadu_si256(src.as_ptr() as *const __m256i)
    }
    #[inline(always)]
    unsafe fn store(self, dst: &mut [u64]) {
        assert!(dst.len() >= 4);
        _mm256_storeu_si256(dst.as_mut_ptr() as *mut __m256i, self)
    }
    #[inline(always)]
    unsafe fn splat(x: u64) -> Self {
        _mm256_set1_epi64x(x as i64)
    }
    #[inline(always)]
    unsafe fn add(self, o: Self) -> Self {
        _mm256_add_epi64(self, o)
    }
    #[inline(always)]
    unsafe fn xor(self, o: Self) -> Self {
        _mm256_xor_si256(self, o)
    }
    #[inline(always)]
    unsafe fn rot32(self) -> Self {
        _mm256_shuffle_epi32::<0b10_11_00_01>(self)
    }
    #[inline(always)]
    unsafe fn rot24(self) -> Self {
        // 3-byte right rotation via a byte shuffle
        let m = _mm256_setr_epi8(
            3, 4, 5, 6, 7, 0, 1, 2, 11, 12, 13, 14, 15, 8, 9, 10, 3, 4, 5, 6, 7, 0, 1, 2, 11, 12, 13, 14, 15, 8, 9, 10,
        );
        _mm256_shuffle_epi8(self, m)
    }
    #[inline(always)]
    unsafe fn rot16(self) -> Self {
        let m = _mm256_setr_epi8(
            2, 3, 4, 5, 6, 7, 0, 1, 10, 11, 12, 13, 14, 15, 8, 9, 2, 3, 4, 5, 6, 7, 0, 1, 10, 11, 12, 13, 14, 15, 8, 9,
        );
        _mm256_shuffle_epi8(self, m)
    }
    #[inline(always)]
    unsafe fn rot63(self) -> Self {
        _mm256_or_si256(_mm256_srli_epi64::<63>(self), _mm256_add_epi64(self, self))
    }
}

#[target_feature(enable = "avx2")]
pub(super) unsafe fn compress_jobs(jobs: &[Job], out: &mut [[u64; 8]]) {
    super::generic::compress_jobs::<__m256i>(jobs, out)
}
