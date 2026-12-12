//! wasm32 simd128 (128 bit = 2 lanes of 64 bit).
//! WebAssembly cannot detect CPU features at run time, so this is only enabled
//! when built with `RUSTFLAGS="-C target-feature=+simd128"`.

use super::{Job, Lanes};
use std::arch::wasm32::*;

impl Lanes for v128 {
    const N: usize = 2;
    #[inline(always)]
    unsafe fn load(src: &[u64]) -> Self {
        assert!(src.len() >= 2);
        v128_load(src.as_ptr() as *const v128)
    }
    #[inline(always)]
    unsafe fn store(self, dst: &mut [u64]) {
        assert!(dst.len() >= 2);
        v128_store(dst.as_mut_ptr() as *mut v128, self)
    }
    #[inline(always)]
    unsafe fn splat(x: u64) -> Self {
        u64x2_splat(x)
    }
    #[inline(always)]
    unsafe fn add(self, o: Self) -> Self {
        u64x2_add(self, o)
    }
    #[inline(always)]
    unsafe fn xor(self, o: Self) -> Self {
        v128_xor(self, o)
    }
    #[inline(always)]
    unsafe fn rot32(self) -> Self {
        i32x4_shuffle::<1, 0, 3, 2>(self, self)
    }
    #[inline(always)]
    unsafe fn rot24(self) -> Self {
        i8x16_shuffle::<3, 4, 5, 6, 7, 0, 1, 2, 11, 12, 13, 14, 15, 8, 9, 10>(self, self)
    }
    #[inline(always)]
    unsafe fn rot16(self) -> Self {
        i8x16_shuffle::<2, 3, 4, 5, 6, 7, 0, 1, 10, 11, 12, 13, 14, 15, 8, 9>(self, self)
    }
    #[inline(always)]
    unsafe fn rot63(self) -> Self {
        v128_or(u64x2_shr(self, 63), u64x2_add(self, self))
    }
}

#[target_feature(enable = "simd128")]
pub(super) unsafe fn compress_jobs(jobs: &[Job], out: &mut [[u64; 8]]) {
    super::generic::compress_jobs::<v128>(jobs, out)
}
