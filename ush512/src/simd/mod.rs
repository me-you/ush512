//! SIMD backends that run several compressions at once, and selection of the backend for the CPU.
//!
//! - Each CPU file only implements the basic operations of [`Lanes`] (a vector of N 64-bit values).
//! - The compression function itself exists once, in [`generic`], shared by all backends.
//! - `unsafe` is confined to this directory (the rest of the crate forbids `unsafe`).
#![allow(unsafe_code)]
// On targets with no SIMD backend (e.g. WASM without simd128) the shared code is unused
#![cfg_attr(
    not(any(
        target_arch = "x86_64",
        target_arch = "aarch64",
        all(target_arch = "wasm32", target_feature = "simd128")
    )),
    allow(dead_code)
)]

pub(crate) mod generic;

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "x86_64")]
mod avx512;
#[cfg(target_arch = "x86_64")]
mod sse2;

#[cfg(target_arch = "aarch64")]
mod neon;

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod wasm;

use std::fmt;

/// Input of one compression. Holds keys and chaining values, so work Vecs are wrapped in `Zeroizing`.
#[derive(Clone, Copy, Default)]
pub(crate) struct Job {
    pub cv: [u64; 8],
    pub block: [u64; 16],
    pub counter: u64,
    pub block_len: u64,
    pub flags: u64,
}

// Copy + Default, so it can be wiped by a volatile write of Default (all zero)
impl zeroize::DefaultIsZeroes for Job {}

/// Backend kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Backend {
    /// Works on every CPU (no SIMD, one compression at a time).
    Portable,
    /// x86_64: SSE2 (2 lanes). Available on every x86_64 CPU, but with 2 x 64 bit the shuffling
    /// usually costs more than it saves and it is slower than Portable, so it is never chosen automatically.
    Sse2,
    /// x86_64: AVX2 (4 lanes).
    Avx2,
    /// x86_64: AVX-512F (8 lanes).
    Avx512,
    /// aarch64: NEON (2 lanes). 5–20% faster than Portable on Apple M-series.
    Neon,
    /// wasm32: simd128 (2 lanes). Only when built with `-C target-feature=+simd128`.
    /// Measured slower than Portable on Node.js, so it is never chosen automatically.
    Simd128,
}

impl Backend {
    /// All kinds (including ones not available on this target).
    pub const ALL: [Backend; 6] = [
        Backend::Portable,
        Backend::Sse2,
        Backend::Avx2,
        Backend::Avx512,
        Backend::Neon,
        Backend::Simd128,
    ];

    /// Number of compressions computed at once.
    pub fn lanes(self) -> usize {
        match self {
            Backend::Portable => 1,
            Backend::Sse2 | Backend::Neon | Backend::Simd128 => 2,
            Backend::Avx2 => 4,
            Backend::Avx512 => 8,
        }
    }

    /// Display name.
    pub fn name(self) -> &'static str {
        match self {
            Backend::Portable => "portable",
            Backend::Sse2 => "sse2",
            Backend::Avx2 => "avx2",
            Backend::Avx512 => "avx512",
            Backend::Neon => "neon",
            Backend::Simd128 => "simd128",
        }
    }

    /// Whether this CPU supports it (checked at run time).
    pub fn is_available(self) -> bool {
        match self {
            Backend::Portable => true,
            #[cfg(target_arch = "x86_64")]
            Backend::Sse2 => std::arch::is_x86_feature_detected!("sse2"),
            #[cfg(target_arch = "x86_64")]
            Backend::Avx2 => std::arch::is_x86_feature_detected!("avx2"),
            #[cfg(target_arch = "x86_64")]
            Backend::Avx512 => std::arch::is_x86_feature_detected!("avx512f"),
            #[cfg(target_arch = "aarch64")]
            Backend::Neon => std::arch::is_aarch64_feature_detected!("neon"),
            #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
            Backend::Simd128 => true,
            #[allow(unreachable_patterns)]
            _ => false,
        }
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Priority of automatic selection.
///
/// SSE2 / simd128 (2 x 64-bit lanes) were not faster than Portable in measurements
/// (SSE2: real x86 hardware, simd128: Node.js), so they are not chosen automatically. They can still be selected.
/// NEON was 5–20% faster than Portable on real Apple M-series hardware, so it is chosen automatically.
const AUTO_ORDER: [Backend; 3] = [Backend::Avx512, Backend::Avx2, Backend::Neon];

/// The fastest backend for this CPU (detected on first use and cached).
pub fn detected() -> Backend {
    static DETECTED: std::sync::OnceLock<Backend> = std::sync::OnceLock::new();
    *DETECTED.get_or_init(|| {
        for b in AUTO_ORDER {
            if b.is_available() {
                return b;
            }
        }
        Backend::Portable
    })
}

/// Backends available on this CPU.
pub fn available() -> Vec<Backend> {
    Backend::ALL.into_iter().filter(|b| b.is_available()).collect()
}

/// Compresses `jobs[i]` and writes the chaining value (= the 512-bit root output) to `out[i]`.
pub(crate) fn compress_jobs(backend: Backend, jobs: &[Job], out: &mut [[u64; 8]]) {
    assert!(out.len() >= jobs.len());
    // Safety: always check here so that unsupported instructions are never executed
    assert!(backend.is_available(), "backend {backend} is not available on this CPU");
    match backend {
        Backend::Portable => {
            for (j, o) in jobs.iter().zip(out.iter_mut()) {
                *o = crate::first_8(crate::compress(&j.cv, &j.block, j.counter, j.block_len, j.flags));
            }
        }
        // SAFETY: CPU support was just checked with is_available()
        #[cfg(target_arch = "x86_64")]
        Backend::Sse2 => unsafe { sse2::compress_jobs(jobs, out) },
        #[cfg(target_arch = "x86_64")]
        Backend::Avx2 => unsafe { avx2::compress_jobs(jobs, out) },
        #[cfg(target_arch = "x86_64")]
        Backend::Avx512 => unsafe { avx512::compress_jobs(jobs, out) },
        #[cfg(target_arch = "aarch64")]
        Backend::Neon => unsafe { neon::compress_jobs(jobs, out) },
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        Backend::Simd128 => unsafe { wasm::compress_jobs(jobs, out) },
        #[allow(unreachable_patterns)]
        _ => unreachable!(),
    }
}

/// Basic operations on a vector of N 64-bit values.
///
/// # Safety
/// Implementations use the matching CPU instructions. Callers must guarantee that those
/// instructions are available (call from inside a `#[target_feature]` function).
pub(crate) trait Lanes: Copy {
    const N: usize;
    /// Loads `src[..N]`.
    unsafe fn load(src: &[u64]) -> Self;
    /// Stores to `dst[..N]`.
    unsafe fn store(self, dst: &mut [u64]);
    unsafe fn splat(x: u64) -> Self;
    unsafe fn add(self, o: Self) -> Self;
    unsafe fn xor(self, o: Self) -> Self;
    unsafe fn rot32(self) -> Self;
    unsafe fn rot24(self) -> Self;
    unsafe fn rot16(self) -> Self;
    unsafe fn rot63(self) -> Self;
}
