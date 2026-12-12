//! # USH-512 — USH (Unified Scalable Hash)
//!
//! A 512-bit hash function that extends the BLAKE3 structure to 64-bit words.
//!
//! | | BLAKE3 | USH-512 |
//! |---|---|---|
//! | Word | 32 bit | 64 bit |
//! | Internal state | 512 bit | 1024 bit |
//! | Chaining value / key | 256 bit | 512 bit |
//! | Block | 64 B | 128 B |
//! | Chunk | 1024 B (16 blocks) | 1024 B (8 blocks) |
//! | Rounds | 7 | 12 |
//! | G rotations | 16, 12, 8, 7 | 32, 24, 16, 63 (same as BLAKE2b) |
//! | IV | SHA-256 IV | SHA-512 IV (same as BLAKE2b) |
//! | Default output | 256 bit | 512 bit (86 base62 / 128 base16 chars) |
//!
//! The message permutation, flags, tree structure and keyed / key-derivation modes are the same as BLAKE3.
//! State word 13 (the upper half of the counter in BLAKE3) holds [`VERSION`]: a future change to
//! the specification uses a new value, which separates the versions into different domains. This
//! does not rule out an accidental match between outputs of different versions; to tell versions
//! apart when storing hashes, record the version next to the hash. See `SPEC.md`.
//!
//! ## Automatic backend selection
//!
//! The one-shot API ([`hash`], [`hash_many`], ...) checks the CPU on the first call and picks the
//! fastest backend (x86_64: AVX-512 → AVX2 → portable; aarch64: NEON). All backends give identical results.
//! Use the [`backend`] module to see which backends are available and to pick one explicitly.
//!
//! ⚠️ USH is an experimental cryptographic hash function that has not yet undergone independent
//! cryptanalysis. Its security properties are design targets, not established guarantees. It is not
//! recommended for security-critical production use until independently reviewed.
//!
//! ```
//! let h = ush512::hash(b"hello");
//! assert_eq!(h.to_base62().len(), 86);   // default text form
//! assert_eq!(h.to_base16().len(), 128);
//! assert_eq!(h.to_base62().parse::<ush512::Hash>().unwrap(), h);
//! ```

// unsafe is only allowed inside the simd module (direct use of CPU instructions)
#![deny(unsafe_code)]

mod simd;

use subtle::ConstantTimeEq;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use std::fmt;

/// Specification version. Included in every call of the compression function.
pub const VERSION: u64 = 1;
/// Output length in bytes.
pub const OUT_LEN: usize = 64;
/// Key length in bytes.
pub const KEY_LEN: usize = 64;
/// Block length in bytes.
pub const BLOCK_LEN: usize = 128;
/// Chunk length in bytes.
pub const CHUNK_LEN: usize = 1024;
/// Number of rounds.
pub const ROUNDS: usize = 12;
/// Maximum key length in bytes for [`derive_key_long`] / [`DeriveKeyHasher::finalize_long`].
pub const MAX_DERIVED_KEY_LEN: usize = 4096;

const CHUNK_START: u64 = 1 << 0;
const CHUNK_END: u64 = 1 << 1;
const PARENT: u64 = 1 << 2;
const ROOT: u64 = 1 << 3;
const KEYED_HASH: u64 = 1 << 4;
const DERIVE_KEY_CONTEXT: u64 = 1 << 5;
const DERIVE_KEY_MATERIAL: u64 = 1 << 6;

/// Whether the mode uses a key (keyed hash or key derivation). The internal state of these modes is zeroed on drop.
/// Plain hashing does not zero automatically, for speed (an explicit zeroize() is still possible).
#[inline(always)]
fn is_secret(flags: u64) -> bool {
    flags & (KEYED_HASH | DERIVE_KEY_CONTEXT | DERIVE_KEY_MATERIAL) != 0
}

/// For tests: counts how many times each type's zeroize() was called (does nothing outside tests).
#[inline(always)]
fn hook(_name: &'static str) {
    #[cfg(test)]
    zeroize_hook::hit(_name);
}

#[cfg(test)]
mod zeroize_hook {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static COUNTS: RefCell<HashMap<&'static str, usize>> = RefCell::new(HashMap::new());
    }
    pub fn hit(name: &'static str) {
        COUNTS.with(|c| *c.borrow_mut().entry(name).or_default() += 1);
    }
    pub fn count(name: &'static str) -> usize {
        COUNTS.with(|c| c.borrow().get(name).copied().unwrap_or(0))
    }
}

const IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

const MSG_PERMUTATION: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

/// Input size from which multithreading is used (smaller inputs use one thread).
const PARALLEL_MIN: usize = 64 * CHUNK_LEN;

// ---------------------------------------------------------------------------
// Compression function
// ---------------------------------------------------------------------------

#[inline(always)]
fn g(s: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, mx: u64, my: u64) {
    s[a] = s[a].wrapping_add(s[b]).wrapping_add(mx);
    s[d] = (s[d] ^ s[a]).rotate_right(32);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_right(24);
    s[a] = s[a].wrapping_add(s[b]).wrapping_add(my);
    s[d] = (s[d] ^ s[a]).rotate_right(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_right(63);
}

#[inline(always)]
fn round(s: &mut [u64; 16], m: &[u64; 16]) {
    // columns
    g(s, 0, 4, 8, 12, m[0], m[1]);
    g(s, 1, 5, 9, 13, m[2], m[3]);
    g(s, 2, 6, 10, 14, m[4], m[5]);
    g(s, 3, 7, 11, 15, m[6], m[7]);
    // diagonals
    g(s, 0, 5, 10, 15, m[8], m[9]);
    g(s, 1, 6, 11, 12, m[10], m[11]);
    g(s, 2, 7, 8, 13, m[12], m[13]);
    g(s, 3, 4, 9, 14, m[14], m[15]);
}

#[inline(always)]
fn permute(m: &mut [u64; 16]) {
    let mut p = [0u64; 16];
    for i in 0..16 {
        p[i] = m[MSG_PERMUTATION[i]];
    }
    *m = p;
}

fn compress(cv: &[u64; 8], block: &[u64; 16], counter: u64, block_len: u64, flags: u64) -> [u64; 16] {
    let mut s = [
        cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7], IV[0], IV[1], IV[2], IV[3], counter, VERSION,
        block_len, flags,
    ];
    let mut m = *block;
    for r in 0..ROUNDS {
        round(&mut s, &m);
        if r + 1 < ROUNDS {
            permute(&mut m);
        }
    }
    for i in 0..8 {
        s[i] ^= s[i + 8];
        s[i + 8] ^= cv[i];
    }
    s
}

fn first_8(s: [u64; 16]) -> [u64; 8] {
    s[..8].try_into().unwrap()
}

fn words_from_le(bytes: &[u8]) -> [u64; 16] {
    let mut w = [0u64; 16];
    for (i, c) in bytes.as_chunks::<8>().0.iter().enumerate() {
        w[i] = u64::from_le_bytes(*c);
    }
    w
}

fn key_words(key: &[u8; KEY_LEN]) -> [u64; 8] {
    let mut w = [0u64; 8];
    for (i, c) in key.as_chunks::<8>().0.iter().enumerate() {
        w[i] = u64::from_le_bytes(*c);
    }
    w
}

// ---------------------------------------------------------------------------
// Output / ChunkState
// ---------------------------------------------------------------------------

// Holds key, chaining values and input data, so it is zeroed on drop (and is not Copy)
#[derive(Clone)]
struct Output {
    input_cv: [u64; 8],
    block: [u64; 16],
    counter: u64,
    block_len: u64,
    flags: u64,
}

impl Output {
    fn chaining_value(&self) -> [u64; 8] {
        first_8(compress(
            &self.input_cv,
            &self.block,
            self.counter,
            self.block_len,
            self.flags,
        ))
    }

    fn root_bytes(&self, mut out: &mut [u8], mut block_counter: u64, mut skip: usize) {
        while !out.is_empty() {
            let mut w = compress(
                &self.input_cv,
                &self.block,
                block_counter,
                self.block_len,
                self.flags | ROOT,
            );
            let mut buf = [0u8; BLOCK_LEN];
            for (i, x) in w.iter().enumerate() {
                buf[i * 8..i * 8 + 8].copy_from_slice(&x.to_le_bytes());
            }
            let avail = &buf[skip..];
            let n = avail.len().min(out.len());
            out[..n].copy_from_slice(&avail[..n]);
            out = &mut out[n..];
            skip = 0;
            block_counter += 1;
            if is_secret(self.flags) {
                // Both stack copies of this output block (a derived key or MAC)
                w.zeroize();
                buf.zeroize();
            }
        }
    }
}

impl Zeroize for Output {
    fn zeroize(&mut self) {
        hook("Output");
        self.input_cv.zeroize();
        self.block.zeroize();
        self.counter.zeroize();
        self.block_len.zeroize();
        self.flags.zeroize();
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if is_secret(self.flags) {
            self.zeroize();
        }
    }
}

#[derive(Clone)]
struct ChunkState {
    cv: [u64; 8],
    chunk_counter: u64,
    block: [u8; BLOCK_LEN],
    block_len: usize,
    blocks_compressed: u64,
    flags: u64,
}

impl ChunkState {
    fn new(key: [u64; 8], chunk_counter: u64, flags: u64) -> Self {
        ChunkState {
            cv: key,
            chunk_counter,
            block: [0; BLOCK_LEN],
            block_len: 0,
            blocks_compressed: 0,
            flags,
        }
    }

    fn len(&self) -> usize {
        BLOCK_LEN * self.blocks_compressed as usize + self.block_len
    }

    fn start_flag(&self) -> u64 {
        if self.blocks_compressed == 0 {
            CHUNK_START
        } else {
            0
        }
    }

    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.block_len == BLOCK_LEN {
                let w = words_from_le(&self.block);
                self.cv = first_8(compress(
                    &self.cv,
                    &w,
                    self.chunk_counter,
                    BLOCK_LEN as u64,
                    self.flags | self.start_flag(),
                ));
                self.blocks_compressed += 1;
                self.block = [0; BLOCK_LEN];
                self.block_len = 0;
            }
            let take = (BLOCK_LEN - self.block_len).min(input.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&input[..take]);
            self.block_len += take;
            input = &input[take..];
        }
    }

    fn output(&self) -> Output {
        Output {
            input_cv: self.cv,
            block: words_from_le(&self.block),
            counter: self.chunk_counter,
            block_len: self.block_len as u64,
            flags: self.flags | self.start_flag() | CHUNK_END,
        }
    }
}

impl Zeroize for ChunkState {
    fn zeroize(&mut self) {
        hook("ChunkState");
        self.cv.zeroize();
        self.chunk_counter.zeroize();
        self.block.zeroize();
        self.block_len.zeroize();
        self.blocks_compressed.zeroize();
        self.flags.zeroize();
    }
}

impl Drop for ChunkState {
    fn drop(&mut self) {
        if is_secret(self.flags) {
            self.zeroize();
        }
    }
}

fn parent_output(left: [u64; 8], right: [u64; 8], key: [u64; 8], flags: u64) -> Output {
    let mut block = [0u64; 16];
    block[..8].copy_from_slice(&left);
    block[8..].copy_from_slice(&right);
    Output {
        input_cv: key,
        block,
        counter: 0,
        block_len: BLOCK_LEN as u64,
        flags: PARENT | flags,
    }
}

// ---------------------------------------------------------------------------
// Hash
// ---------------------------------------------------------------------------

/// A 512-bit hash value.
#[derive(Clone, Copy)]
pub struct Hash([u8; OUT_LEN]);

impl Hash {
    /// The raw bytes.
    pub fn as_bytes(&self) -> &[u8; OUT_LEN] {
        &self.0
    }

    /// Base16 (`0-9a-f`, lowercase), 128 characters.
    pub fn to_base16(&self) -> String {
        const H: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(OUT_LEN * 2);
        for &b in &self.0 {
            s.push(H[(b >> 4) as usize] as char);
            s.push(H[(b & 15) as usize] as char);
        }
        s
    }

    /// Parses base16 (128 characters, upper or lower case). Returns `None` if invalid.
    pub fn from_base16(s: &str) -> Option<Self> {
        let s = s.as_bytes();
        if s.len() != BASE16_LEN {
            return None;
        }
        let mut out = [0u8; OUT_LEN];
        let mut bad = 0u8;
        for (o, p) in out.iter_mut().zip(s.as_chunks::<2>().0) {
            let (h, l) = (BASE16_DECODE[p[0] as usize], BASE16_DECODE[p[1] as usize]);
            bad |= (h | l) & 0x10;
            *o = h << 4 | (l & 0x0f);
        }
        (bad == 0).then_some(Hash(out))
    }

    /// Base62 (`0-9A-Za-z`), fixed length of 86 characters.
    ///
    /// The bytes are read as one big-endian integer, written in base 62 and left-padded with `0`.
    /// The alphabet is in ASCII order, so string order equals byte order.
    pub fn to_base62(&self) -> String {
        // Divide a 16 x 32-bit big integer (most significant first) by 62^5 repeatedly, 5 digits at a time
        let mut limbs = [0u32; 16];
        for (l, c) in limbs.iter_mut().zip(self.0.as_chunks::<4>().0) {
            *l = u32::from_be_bytes(*c);
        }
        let mut digits = [b'0'; 90]; // 18 x 5 digits (the top 4 are always 0)
        let mut start = 0; // skip leading limbs that became zero
        for chunk in digits.rchunks_exact_mut(5) {
            let mut rem = 0u64;
            for l in limbs[start..].iter_mut() {
                let cur = (rem << 32) | *l as u64;
                *l = (cur / B62_POW5) as u32;
                rem = cur % B62_POW5;
            }
            while start < 16 && limbs[start] == 0 {
                start += 1;
            }
            let mut r = rem as u32;
            for d in chunk.iter_mut().rev() {
                *d = BASE62_ALPHABET[(r % 62) as usize];
                r /= 62;
            }
            if start == 16 {
                break; // the rest is all 0 (still the initial '0')
            }
        }
        debug_assert!(digits[..4].iter().all(|&c| c == b'0'));
        String::from_utf8(digits[4..].to_vec()).unwrap()
    }

    /// Parses base62 (86 characters). Returns `None` if the length, characters or value range are invalid.
    pub fn from_base62(s: &str) -> Option<Self> {
        let s = s.as_bytes();
        if s.len() != BASE62_LEN {
            return None;
        }
        let mut limbs = [0u32; 16]; // most significant first
                                    // first digit, then the other 85 digits 5 at a time: limbs = limbs * 62^k + value
        let mut mul_add = |mul: u64, add: u64| -> Option<()> {
            let mut carry = add;
            for l in limbs.iter_mut().rev() {
                let cur = *l as u64 * mul + carry;
                *l = cur as u32;
                carry = cur >> 32;
            }
            (carry == 0).then_some(()) // non-zero means the value exceeds 512 bits
        };
        let digit = |c: u8| -> Option<u64> {
            let d = BASE62_DECODE[c as usize];
            (d != 0xff).then_some(d as u64)
        };
        mul_add(62, digit(s[0])?)?;
        for ch in s[1..].as_chunks::<5>().0 {
            let mut v = 0u64;
            for &c in ch {
                v = v * 62 + digit(c)?;
            }
            mul_add(B62_POW5, v)?;
        }
        let mut out = [0u8; OUT_LEN];
        for (o, l) in out.as_chunks_mut::<4>().0.iter_mut().zip(&limbs) {
            *o = l.to_be_bytes();
        }
        Some(Hash(out))
    }
}

/// Character → base16 value (0x10 marks an invalid character).
const BASE16_DECODE: [u8; 256] = {
    let mut t = [0x10u8; 256];
    let mut i = 0;
    while i < 10 {
        t[b'0' as usize + i] = i as u8;
        i += 1;
    }
    let mut i = 0;
    while i < 6 {
        t[b'a' as usize + i] = 10 + i as u8;
        t[b'A' as usize + i] = 10 + i as u8;
        i += 1;
    }
    t
};

const B62_POW5: u64 = 62 * 62 * 62 * 62 * 62;

/// Character → base62 value (0xff marks an invalid character).
const BASE62_DECODE: [u8; 256] = {
    let mut t = [0xffu8; 256];
    let mut i = 0;
    while i < 62 {
        t[BASE62_ALPHABET[i] as usize] = i as u8;
        i += 1;
    }
    t
};

/// Base62 alphabet (in ASCII order).
const BASE62_ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// Characters needed to write 512 bits in base62 (62^86 > 2^512 > 62^85).
pub const BASE62_LEN: usize = 86;
/// Characters of the base16 form (two per byte).
pub const BASE16_LEN: usize = OUT_LEN * 2;

/// For explicit wiping only (`Hash` is `Copy`, so it is not zeroed automatically on drop).
impl Zeroize for Hash {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

impl From<[u8; OUT_LEN]> for Hash {
    fn from(b: [u8; OUT_LEN]) -> Self {
        Hash(b)
    }
}

/// Constant-time comparison with [`subtle`] (best effort: see [`subtle`] for what it can and
/// cannot guarantee on a given compiler and target).
impl PartialEq for Hash {
    fn eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}
impl Eq for Hash {}

impl std::hash::Hash for Hash {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.hash(state)
    }
}

/// Writes the base62 form (86 characters), the default text form. Use [`Hash::to_base16`] for base16.
impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_base62())
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash({})", self.to_base62())
    }
}

/// Parses either text form, told apart by length: base62 (86 characters) or base16 (128 characters).
///
/// ```
/// let h = ush512::hash(b"hello");
/// assert_eq!(h.to_base62().parse::<ush512::Hash>(), Ok(h));
/// assert_eq!(h.to_base16().parse::<ush512::Hash>(), Ok(h));
/// assert!("not a hash".parse::<ush512::Hash>().is_err());
/// ```
impl std::str::FromStr for Hash {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, ParseError> {
        match s.len() {
            BASE62_LEN => Hash::from_base62(s),
            BASE16_LEN => Hash::from_base16(s),
            _ => None,
        }
        .ok_or(ParseError)
    }
}

/// Error from parsing a [`Hash`](struct@Hash): the string is not 86 base62 or 128 base16 characters
/// (or its base62 value exceeds 512 bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError;

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a valid USH-512 hash (expected 86 base62 or 128 base16 characters)")
    }
}

impl std::error::Error for ParseError {}

// ---------------------------------------------------------------------------
// Hasher (streaming)
// ---------------------------------------------------------------------------

/// Error for using a value after `zeroize()`. Stops even in release builds so that a wiped hasher
/// never silently returns a wrong hash.
#[cold]
#[inline(never)]
fn used_after_zeroize(what: &str) -> ! {
    panic!("ush512: cannot use {what} after zeroize()")
}

/// Streaming hasher (plain and keyed). Use [`DeriveKeyHasher`] for key derivation.
///
/// In keyed mode the key, intermediate chaining values and buffered input are zeroed on drop.
/// Plain mode ([`Hasher::new`]) does not zero automatically, for speed.
/// Each `Clone` is zeroed separately when it is dropped.
/// [`Zeroize::zeroize`] wipes it explicitly. Using it after that panics.
pub struct Hasher {
    chunk: ChunkState,
    key: [u64; 8],
    cv_stack: Vec<[u64; 8]>,
    flags: u64,
    wiped: bool,
}

/// Room for the deepest possible chaining-value stack, so that it is never reallocated
/// (a reallocation would leave a copy of secret chaining values in freed memory).
/// A stack of depth d needs 2^d chunks of 1024 bytes, so 2^64 input bytes need at most 54.
const CV_STACK_CAP: usize = 64;

impl Default for Hasher {
    fn default() -> Self {
        Self::new()
    }
}

// Written by hand: `Vec::clone` only allocates the current length, and a later `push` would
// reallocate the stack and leave the old copy of the chaining values unwiped.
impl Clone for Hasher {
    fn clone(&self) -> Self {
        let mut cv_stack = Vec::with_capacity(CV_STACK_CAP);
        cv_stack.extend_from_slice(&self.cv_stack);
        Hasher {
            chunk: self.chunk.clone(),
            key: self.key,
            cv_stack,
            flags: self.flags,
            wiped: self.wiped,
        }
    }
}

impl Hasher {
    fn with(key: [u64; 8], flags: u64) -> Self {
        Hasher {
            chunk: ChunkState::new(key, 0, flags),
            key,
            cv_stack: Vec::with_capacity(CV_STACK_CAP),
            flags,
            wiped: false,
        }
    }

    /// Plain hashing.
    pub fn new() -> Self {
        Self::with(IV, 0)
    }

    /// Keyed hashing (MAC).
    pub fn new_keyed(key: &[u8; KEY_LEN]) -> Self {
        let mut kw = key_words(key);
        let h = Self::with(kw, KEYED_HASH);
        kw.zeroize();
        h
    }

    /// Creates a key-derivation hasher (same as [`DeriveKeyHasher::new`]).
    pub fn new_derive_key(context: &str) -> DeriveKeyHasher {
        DeriveKeyHasher::new(context)
    }

    #[inline(always)]
    fn check(&self) {
        if self.wiped {
            used_after_zeroize("Hasher");
        }
    }

    // The chaining-value stack is merged lazily, as in BLAKE3: a completed subtree is only combined
    // with its sibling once more input has arrived. Until then its two children stay on the stack,
    // so `finalize` can still build the root node from them (the root is compressed with ROOT).

    /// Merges completed subtrees, so that the stack holds one entry per set bit of `chunk_counter`
    /// (the number of chunks before the next one to be pushed).
    fn merge_cv_stack(&mut self, chunk_counter: u64) {
        let post_merge_len = chunk_counter.count_ones() as usize;
        while self.cv_stack.len() > post_merge_len {
            let mut right = self.cv_stack.pop().unwrap();
            let mut left = self.cv_stack.pop().unwrap();
            let cv = parent_output(left, right, self.key, self.flags).chaining_value();
            if is_secret(self.flags) {
                left.zeroize();
                right.zeroize();
            }
            self.cv_stack.push(cv);
        }
    }

    /// Pushes the chaining value of the subtree that starts at chunk `chunk_counter`.
    fn push_cv(&mut self, cv: [u64; 8], chunk_counter: u64) {
        self.merge_cv_stack(chunk_counter);
        debug_assert!(
            self.cv_stack.len() < self.cv_stack.capacity(),
            "cv_stack must not reallocate"
        );
        self.cv_stack.push(cv);
    }

    /// Adds input.
    ///
    /// Whole subtrees of a large `input` are hashed with SIMD on the current thread, so one large
    /// call is much faster than many small ones (a few MiB per call reaches full speed).
    /// Use [`update_with_threads`](Self::update_with_threads) to also use other threads.
    pub fn update(&mut self, input: &[u8]) -> &mut Self {
        self.update_inner(input, 1)
    }

    /// Adds input, using up to `threads` threads (including the current one) for large inputs.
    ///
    /// Threads are started for this call only and only for parts of at least 64 KiB; `threads`
    /// values of 0 and 1 both mean the current thread only. The result does not depend on `threads`.
    pub fn update_with_threads(&mut self, input: &[u8], threads: usize) -> &mut Self {
        self.update_inner(input, threads.max(1))
    }

    fn update_inner(&mut self, mut input: &[u8], threads: usize) -> &mut Self {
        self.check();
        // Finish a partly filled chunk first
        if self.chunk.len() > 0 {
            let take = (CHUNK_LEN - self.chunk.len()).min(input.len());
            self.chunk.update(&input[..take]);
            input = &input[take..];
            if input.is_empty() {
                // The chunk may be the last one: keep it until more input arrives
                return self;
            }
            let counter = self.chunk.chunk_counter;
            let cv = self.chunk.output().chaining_value();
            self.push_cv(cv, counter);
            self.chunk = ChunkState::new(self.key, counter + 1, self.flags);
        }
        // Then whole subtrees: the largest power of two that fits and is aligned to the position
        // in the tree. At least one chunk (possibly partial) is always left for the chunk state,
        // except when the subtree takes all of the input; its two children then stay on the stack.
        let backend = backend::detected();
        while input.len() > CHUNK_LEN {
            let counter = self.chunk.chunk_counter;
            let mut sub_len = 1usize << (usize::BITS - 1 - input.len().leading_zeros());
            while (counter * CHUNK_LEN as u64) & (sub_len as u64 - 1) != 0 {
                sub_len /= 2;
            }
            let sub_chunks = (sub_len / CHUNK_LEN) as u64;
            let t = if sub_len >= PARALLEL_MIN { threads } else { 1 };
            let out = subtree_output(backend, &input[..sub_len], counter, self.key, self.flags, t);
            if sub_chunks == 1 {
                self.push_cv(out.chaining_value(), counter);
            } else {
                // A subtree of 2^k chunks ends in a parent node whose block is left || right
                let mut left: [u64; 8] = out.block[..8].try_into().unwrap();
                let mut right: [u64; 8] = out.block[8..].try_into().unwrap();
                self.push_cv(left, counter);
                self.push_cv(right, counter + sub_chunks / 2);
                if is_secret(self.flags) {
                    left.zeroize();
                    right.zeroize();
                }
            }
            self.chunk = ChunkState::new(self.key, counter + sub_chunks, self.flags);
            input = &input[sub_len..];
        }
        if !input.is_empty() {
            self.chunk.update(input);
            self.merge_cv_stack(self.chunk.chunk_counter);
        }
        self
    }

    fn root_output(&self) -> Output {
        let n = self.cv_stack.len();
        // Either the current chunk is the last node, or (when the input ended exactly at a subtree
        // boundary) the two topmost entries are the children of the last node
        let (mut out, mut rest) = if self.chunk.len() > 0 || n == 0 {
            (self.chunk.output(), n)
        } else {
            debug_assert!(n >= 2);
            (
                parent_output(self.cv_stack[n - 2], self.cv_stack[n - 1], self.key, self.flags),
                n - 2,
            )
        };
        while rest > 0 {
            out = parent_output(self.cv_stack[rest - 1], out.chaining_value(), self.key, self.flags);
            rest -= 1;
        }
        out
    }

    /// Returns the 512-bit hash.
    pub fn finalize(&self) -> Hash {
        let mut b = [0u8; OUT_LEN];
        self.finalize_xof().fill(&mut b);
        Hash(b)
    }

    /// Extendable output reader (the first 64 bytes equal `finalize`).
    pub fn finalize_xof(&self) -> OutputReader {
        self.check();
        OutputReader {
            out: self.root_output(),
            pos: 0,
            wiped: false,
        }
    }
}

impl Zeroize for Hasher {
    fn zeroize(&mut self) {
        hook("Hasher");
        self.chunk.zeroize();
        self.key.zeroize();
        self.cv_stack.zeroize(); // overwrites the elements and the spare capacity, then clears
        self.flags.zeroize();
        self.wiped = true;
    }
}

impl Drop for Hasher {
    fn drop(&mut self) {
        if is_secret(self.flags) {
            self.zeroize();
        }
    }
}

impl ZeroizeOnDrop for Hasher {}

/// Streaming hasher for key derivation.
///
/// The result is only available as a [`DerivedKey`], which is zeroed on drop (never as a [`Hash`](struct@Hash), which is not).
/// The internal state is zeroed on drop. Using it after `zeroize()` panics.
#[derive(Clone)]
pub struct DeriveKeyHasher {
    inner: Hasher,
}

impl DeriveKeyHasher {
    /// `context` should be a hard-coded string that is fixed within the application (e.g. "myapp 2026-11 session key").
    pub fn new(context: &str) -> Self {
        let mut h = Hasher::with(IV, DERIVE_KEY_CONTEXT);
        h.update(context.as_bytes());
        let mut ck = Zeroizing::new([0u8; KEY_LEN]);
        h.finalize_xof().fill(&mut *ck);
        let mut kw = key_words(&ck);
        let inner = Hasher::with(kw, DERIVE_KEY_MATERIAL);
        kw.zeroize();
        DeriveKeyHasher { inner }
    }

    /// Adds key material.
    pub fn update(&mut self, input: &[u8]) -> &mut Self {
        if self.inner.wiped {
            used_after_zeroize("DeriveKeyHasher");
        }
        self.inner.update(input);
        self
    }

    /// Returns a 64-byte key.
    pub fn finalize(&self) -> DerivedKey {
        let mut k = DerivedKey([0u8; KEY_LEN]);
        self.finalize_xof().fill(&mut k.0);
        k
    }

    /// Returns a key of any length (`len` bytes) as a [`DerivedKeyVec`], which is zeroed on drop.
    ///
    /// Different lengths do not give independent keys: a shorter key is a prefix of a longer one, and
    /// the first 64 bytes equal [`finalize`](Self::finalize). Always use a different `context` per purpose.
    ///
    /// Panics if `len` is 0 or greater than [`MAX_DERIVED_KEY_LEN`].
    pub fn finalize_long(&self, len: usize) -> DerivedKeyVec {
        if len == 0 {
            panic!("ush512: key length must not be 0");
        }
        if len > MAX_DERIVED_KEY_LEN {
            panic!("ush512: key length must be at most {MAX_DERIVED_KEY_LEN} bytes (got {len})");
        }
        // Allocate the exact length once and write into it (growing would leave old copies behind)
        let mut k = DerivedKeyVec(vec![0u8; len]);
        self.finalize_xof().fill(&mut k.0);
        k
    }

    /// Extendable output (the first 64 bytes equal `finalize`). Wiping the output buffer is the caller's job.
    /// Prefer [`finalize_long`](Self::finalize_long), which is zeroed automatically.
    pub fn finalize_xof(&self) -> OutputReader {
        if self.inner.wiped {
            used_after_zeroize("DeriveKeyHasher");
        }
        self.inner.finalize_xof()
    }
}

impl Zeroize for DeriveKeyHasher {
    fn zeroize(&mut self) {
        self.inner.zeroize();
    }
}

// inner (Hasher) is in key-derivation mode, so its own Drop wipes it
impl ZeroizeOnDrop for DeriveKeyHasher {}

/// Extendable output. In keyed and key-derivation modes the internal state is zeroed on drop.
/// Using it after `zeroize()` panics.
#[derive(Clone)]
pub struct OutputReader {
    out: Output,
    pos: u64,
    wiped: bool,
}

impl OutputReader {
    /// Fills `buf` with the next output bytes.
    pub fn fill(&mut self, buf: &mut [u8]) {
        if self.wiped {
            used_after_zeroize("OutputReader");
        }
        let bc = self.pos / BLOCK_LEN as u64;
        let skip = (self.pos % BLOCK_LEN as u64) as usize;
        self.out.root_bytes(buf, bc, skip);
        self.pos += buf.len() as u64;
    }
}

impl Zeroize for OutputReader {
    fn zeroize(&mut self) {
        self.out.zeroize();
        self.pos.zeroize();
        self.wiped = true;
    }
}

// out (Output) wipes itself in its own Drop
impl ZeroizeOnDrop for OutputReader {}

/// Result of key derivation ([`derive_key`] / [`DeriveKeyHasher::finalize`]), 64 bytes.
///
/// - Zeroed on drop (each `Clone` is zeroed too).
/// - `Debug` does not show the contents.
/// - Comparison (`==`) is constant-time (best effort, with [`subtle`]).
#[derive(Clone)]
pub struct DerivedKey([u8; KEY_LEN]);

impl DerivedKey {
    /// The key bytes.
    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl Zeroize for DerivedKey {
    fn zeroize(&mut self) {
        hook("DerivedKey");
        self.0.zeroize();
    }
}

impl Drop for DerivedKey {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl ZeroizeOnDrop for DerivedKey {}

impl PartialEq for DerivedKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}
impl Eq for DerivedKey {}

impl fmt::Debug for DerivedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DerivedKey(<redacted>)")
    }
}

/// A key of any length (result of [`derive_key_long`] / [`DeriveKeyHasher::finalize_long`]).
///
/// - Zeroed on drop (each `Clone` is zeroed too).
/// - `Debug` shows neither the contents nor the length (use [`len`](Self::len) in code).
/// - Comparison (`==`) is constant-time for equal lengths (best effort, with [`subtle`]; the length is not treated as secret).
#[derive(Clone)]
pub struct DerivedKeyVec(Vec<u8>);

impl DerivedKeyVec {
    /// The key bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Key length in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it is empty (only after `zeroize()`).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Zeroize for DerivedKeyVec {
    fn zeroize(&mut self) {
        hook("DerivedKeyVec");
        self.0.zeroize(); // overwrites the contents and the spare capacity, then clears
    }
}

impl Drop for DerivedKeyVec {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl ZeroizeOnDrop for DerivedKeyVec {}

impl PartialEq for DerivedKeyVec {
    fn eq(&self, other: &Self) -> bool {
        // subtle returns false at once for different lengths (the length is not secret)
        self.0.as_slice().ct_eq(other.0.as_slice()).into()
    }
}
impl Eq for DerivedKeyVec {}

impl fmt::Debug for DerivedKeyVec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DerivedKeyVec(<redacted>)")
    }
}

// ---------------------------------------------------------------------------
// One-shot API (SIMD + multithreading)
// ---------------------------------------------------------------------------

/// Maximum number of chunks in a subtree processed with SIMD at once (a power of two).
const SIMD_SUBTREE_MAX: u64 = 64;

/// Chunks in the left subtree = the largest power of two less than the total number of chunks.
fn left_chunks(n_chunks: u64) -> u64 {
    debug_assert!(n_chunks >= 2);
    1u64 << (63 - (n_chunks - 1).leading_zeros())
}

fn n_chunks(len: usize) -> u64 {
    (len.max(1) as u64).div_ceil(CHUNK_LEN as u64)
}

/// Processes several inputs of at most one chunk together and returns each chunk's output.
/// With `root = true` the output is the root (= the 512-bit hash itself), otherwise a chaining value.
fn compress_chunks(backend: Backend, items: &[(&[u8], u64)], key: [u64; 8], flags: u64, root: bool) -> Wipe {
    let nb: Vec<usize> = items.iter().map(|(d, _)| d.len().div_ceil(BLOCK_LEN).max(1)).collect();
    let max_b = nb.iter().copied().max().unwrap_or(0);
    // Work area holding keys, chaining values and input. Zeroed after use in keyed modes
    let secret = is_secret(flags);
    let mut cvs = vec![key; items.len()];
    let mut jobs: Vec<simd::Job> = Vec::with_capacity(items.len());
    let mut idx = Vec::with_capacity(items.len());
    let mut out = vec![[0u64; 8]; items.len()];
    for b in 0..max_b {
        jobs.clear();
        idx.clear();
        for (j, ((data, counter), &n)) in items.iter().zip(&nb).enumerate() {
            if b >= n {
                continue;
            }
            let start = b * BLOCK_LEN;
            let end = (start + BLOCK_LEN).min(data.len());
            let mut buf = [0u8; BLOCK_LEN];
            buf[..end - start].copy_from_slice(&data[start..end]);
            let mut f = flags;
            if b == 0 {
                f |= CHUNK_START;
            }
            if b == n - 1 {
                f |= CHUNK_END;
                if root {
                    f |= ROOT;
                }
            }
            jobs.push(simd::Job {
                cv: cvs[j],
                block: words_from_le(&buf),
                counter: *counter,
                block_len: (end - start) as u64,
                flags: f,
            });
            if secret {
                buf.zeroize();
            }
            idx.push(j);
        }
        simd::compress_jobs(backend, &jobs, &mut out);
        for (k, &j) in idx.iter().enumerate() {
            cvs[j] = out[k];
        }
    }
    if secret {
        jobs.zeroize();
        out.zeroize();
    }
    Wipe::new(cvs, secret)
}

/// A Vec that is zeroed on drop, but only in keyed modes.
struct Wipe {
    v: Vec<[u64; 8]>,
    secret: bool,
}

impl Wipe {
    fn new(v: Vec<[u64; 8]>, secret: bool) -> Self {
        Wipe { v, secret }
    }
}

impl std::ops::Deref for Wipe {
    type Target = Vec<[u64; 8]>;
    fn deref(&self) -> &Self::Target {
        &self.v
    }
}

impl Drop for Wipe {
    fn drop(&mut self) {
        if self.secret {
            hook("Wipe");
            self.v.zeroize();
        }
    }
}

/// Compresses adjacent pairs as parent nodes, all together.
fn compress_parents(backend: Backend, cvs: &[[u64; 8]], key: [u64; 8], flags: u64) -> Wipe {
    let secret = is_secret(flags);
    let mut jobs: Vec<simd::Job> = cvs
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| {
            let mut block = [0u64; 16];
            block[..8].copy_from_slice(&p[0]);
            block[8..].copy_from_slice(&p[1]);
            simd::Job {
                cv: key,
                block,
                counter: 0,
                block_len: BLOCK_LEN as u64,
                flags: PARENT | flags,
            }
        })
        .collect();
    let mut out = vec![[0u64; 8]; jobs.len()];
    simd::compress_jobs(backend, &jobs, &mut out);
    if secret {
        jobs.zeroize();
    }
    Wipe::new(out, secret)
}

/// Computes a subtree whose chunk count is a power of two (2..=SIMD_SUBTREE_MAX) with SIMD.
fn simd_subtree(backend: Backend, input: &[u8], chunk_counter: u64, key: [u64; 8], flags: u64) -> Output {
    let items: Vec<(&[u8], u64)> = input
        .chunks(CHUNK_LEN)
        .enumerate()
        .map(|(i, c)| (c, chunk_counter + i as u64))
        .collect();
    let mut cvs = compress_chunks(backend, &items, key, flags, false);
    while cvs.len() > 2 {
        cvs = compress_parents(backend, &cvs, key, flags);
    }
    parent_output(cvs[0], cvs[1], key, flags)
}

/// Computes the (non-root) output of the subtree for `input` (at least one chunk).
fn subtree_output(
    backend: Backend,
    input: &[u8],
    chunk_counter: u64,
    key: [u64; 8],
    flags: u64,
    threads: usize,
) -> Output {
    let n = n_chunks(input.len());
    if n == 1 {
        let mut c = ChunkState::new(key, chunk_counter, flags);
        c.update(input);
        return c.output();
    }
    if n.is_power_of_two() && n <= SIMD_SUBTREE_MAX {
        return simd_subtree(backend, input, chunk_counter, key, flags);
    }
    let split = (left_chunks(n) as usize) * CHUNK_LEN;
    let (l, r) = input.split_at(split);
    let rc = chunk_counter + (split / CHUNK_LEN) as u64;
    let (lcv, rcv) = if threads > 1 && input.len() >= PARALLEL_MIN {
        std::thread::scope(|s| {
            let right = || subtree_output(backend, r, rc, key, flags, threads / 2).chaining_value();
            // Where threads cannot be started (WebAssembly without threads, or a refused spawn),
            // the right half runs on the current thread instead of failing
            match std::thread::Builder::new().spawn_scoped(s, right) {
                Ok(t) => {
                    let lcv =
                        subtree_output(backend, l, chunk_counter, key, flags, threads - threads / 2).chaining_value();
                    (lcv, t.join().unwrap())
                }
                Err(_) => (
                    subtree_output(backend, l, chunk_counter, key, flags, 1).chaining_value(),
                    right(),
                ),
            }
        })
    } else {
        (
            subtree_output(backend, l, chunk_counter, key, flags, 1).chaining_value(),
            subtree_output(backend, r, rc, key, flags, 1).chaining_value(),
        )
    };
    parent_output(lcv, rcv, key, flags)
}

fn threads() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1))
}

fn oneshot(backend: Backend, input: &[u8], key: [u64; 8], flags: u64) -> Hash {
    oneshot_threads(backend, input, key, flags, threads())
}

fn oneshot_threads(backend: Backend, input: &[u8], key: [u64; 8], flags: u64, threads: usize) -> Hash {
    let t = if input.len() >= PARALLEL_MIN { threads.max(1) } else { 1 };
    let out = subtree_output(backend, input, 0, key, flags, t);
    let mut b = [0u8; OUT_LEN];
    out.root_bytes(&mut b, 0, 0);
    Hash(b)
}

fn words_to_hash(w: &[u64; 8]) -> Hash {
    let mut b = [0u8; OUT_LEN];
    for (i, x) in w.iter().enumerate() {
        b[i * 8..i * 8 + 8].copy_from_slice(&x.to_le_bytes());
    }
    Hash(b)
}

fn many(backend: Backend, inputs: &[&[u8]], key: [u64; 8], flags: u64) -> Vec<Hash> {
    let mut res = vec![Hash([0u8; OUT_LEN]); inputs.len()];
    // Inputs of at most one chunk go through SIMD together; larger ones one by one (using SIMD and threads inside)
    let (small, large): (Vec<usize>, Vec<usize>) = (0..inputs.len()).partition(|&i| inputs[i].len() <= CHUNK_LEN);
    let items: Vec<(&[u8], u64)> = small.iter().map(|&i| (inputs[i], 0)).collect();
    for (&i, w) in small
        .iter()
        .zip(compress_chunks(backend, &items, key, flags, true).iter())
    {
        res[i] = words_to_hash(w);
    }
    for i in large {
        res[i] = oneshot(backend, inputs[i], key, flags);
    }
    res
}

/// 512-bit hash (uses the best SIMD backend for the CPU, and multiple threads for large inputs).
///
/// Inputs of 64 KiB or more are split over up to as many threads as the CPU has
/// (`std::thread::available_parallelism`), started for this call only. On a busy server that hashes
/// many large inputs at once, use [`hash_with_threads`] to limit this (1 = current thread only).
pub fn hash(input: &[u8]) -> Hash {
    oneshot(backend::detected(), input, IV, 0)
}

/// 512-bit hash using at most `threads` threads, including the current one (0 and 1 both mean the
/// current thread only, with SIMD). The result is the same as [`hash`].
pub fn hash_with_threads(input: &[u8], threads: usize) -> Hash {
    oneshot_threads(backend::detected(), input, IV, 0, threads)
}

/// 512-bit hash as base16 (`0-9a-f`, 128 characters).
pub fn hash_base16(input: &[u8]) -> String {
    hash(input).to_base16()
}

/// 512-bit hash as base62 (`0-9A-Za-z`, 86 characters).
pub fn hash_base62(input: &[u8]) -> String {
    hash(input).to_base62()
}

/// Keyed hash (MAC). Uses threads for large inputs like [`hash`].
pub fn keyed_hash(key: &[u8; KEY_LEN], input: &[u8]) -> Hash {
    let k = Zeroizing::new(key_words(key));
    oneshot(backend::detected(), input, *k, KEYED_HASH)
}

/// Keyed hash (MAC) using at most `threads` threads (see [`hash_with_threads`]).
pub fn keyed_hash_with_threads(key: &[u8; KEY_LEN], input: &[u8], threads: usize) -> Hash {
    let k = Zeroizing::new(key_words(key));
    oneshot_threads(backend::detected(), input, *k, KEYED_HASH, threads)
}

/// Key derivation (64 bytes). The result is a [`DerivedKey`], which is zeroed on drop.
/// `context` should be a hard-coded string that is fixed within the application.
pub fn derive_key(context: &str, key_material: &[u8]) -> DerivedKey {
    let mut h = DeriveKeyHasher::new(context);
    h.update(key_material);
    h.finalize()
}

/// Key derivation of any length (`len` bytes). The result is a [`DerivedKeyVec`], which is zeroed on drop.
///
/// Different lengths do not give independent keys: a shorter key is a prefix of a longer one, and
/// the first 64 bytes equal [`derive_key`]. Always use a different `context` per purpose.
///
/// Panics if `len` is 0 or greater than [`MAX_DERIVED_KEY_LEN`].
pub fn derive_key_long(context: &str, key_material: &[u8], len: usize) -> DerivedKeyVec {
    let mut h = DeriveKeyHasher::new(context);
    h.update(key_material);
    h.finalize_long(len)
}

/// Hashes many inputs together (fast for large numbers of small inputs, such as DAG nodes).
/// The results are the same as calling [`hash`] on each input.
pub fn hash_many(inputs: &[&[u8]]) -> Vec<Hash> {
    many(backend::detected(), inputs, IV, 0)
}

/// Keyed hash of many inputs together.
pub fn keyed_hash_many(key: &[u8; KEY_LEN], inputs: &[&[u8]]) -> Vec<Hash> {
    let k = Zeroizing::new(key_words(key));
    many(backend::detected(), inputs, *k, KEYED_HASH)
}

/// Backend types and selection.
pub mod backend {
    pub use crate::simd::{available, detected, Backend};

    /// Hashes with the given backend (for tests and benchmarks). `None` if the backend is not available.
    pub fn hash_with(backend: Backend, input: &[u8]) -> Option<crate::Hash> {
        backend
            .is_available()
            .then(|| crate::oneshot(backend, input, crate::IV, 0))
    }

    /// Hashes many inputs with the given backend. `None` if the backend is not available.
    pub fn hash_many_with(backend: Backend, inputs: &[&[u8]]) -> Option<Vec<crate::Hash>> {
        backend
            .is_available()
            .then(|| crate::many(backend, inputs, crate::IV, 0))
    }

    /// Keyed hash with the given backend. `None` if the backend is not available.
    pub fn keyed_hash_with(backend: Backend, key: &[u8; crate::KEY_LEN], input: &[u8]) -> Option<crate::Hash> {
        let k = zeroize::Zeroizing::new(crate::key_words(key));
        backend
            .is_available()
            .then(|| crate::oneshot(backend, input, *k, crate::KEYED_HASH))
    }
}

pub use backend::Backend;

#[cfg(test)]
mod unit {
    use super::*;

    fn all_zero_chunk(c: &ChunkState) -> bool {
        c.cv == [0; 8]
            && c.block == [0; BLOCK_LEN]
            && c.chunk_counter == 0
            && c.block_len == 0
            && c.blocks_compressed == 0
            && c.flags == 0
    }

    /// zeroize() sets the key, chaining values and buffered input to zero
    #[test]
    fn hasher_zeroize_clears_everything() {
        let key = [0xA5u8; KEY_LEN];
        let mut h = Hasher::new_keyed(&key);
        h.update(&[0x5Au8; 5000]); // cross chunk boundaries to fill cv_stack and the pending block
        assert!(!h.cv_stack.is_empty());
        assert_ne!(h.key, [0; 8]);
        h.zeroize();
        assert_eq!(h.key, [0; 8]);
        assert!(h.cv_stack.is_empty());
        assert!(all_zero_chunk(&h.chunk));
        assert_eq!(h.flags, 0);
    }

    /// A clone keeps room for the deepest stack, so it never reallocates (no unwiped old copy)
    #[test]
    fn clone_keeps_cv_stack_capacity() {
        let mut h = Hasher::new_keyed(&[0xA5u8; KEY_LEN]);
        h.update(&[1u8; 3000]);
        let mut c = h.clone();
        assert_eq!(c.cv_stack.capacity(), CV_STACK_CAP);
        assert_eq!(c.cv_stack, h.cv_stack);
        let ptr = c.cv_stack.as_ptr();
        c.update(&vec![2u8; 300 * CHUNK_LEN]);
        assert_eq!(c.cv_stack.as_ptr(), ptr);
        let mut d = Hasher::new_keyed(&[0xA5u8; KEY_LEN]);
        d.update(&[1u8; 3000]).update(&vec![2u8; 300 * CHUNK_LEN]);
        assert_eq!(c.finalize(), d.finalize());

        let k = Hasher::new_derive_key("ctx").clone();
        assert_eq!(k.inner.cv_stack.capacity(), CV_STACK_CAP);
    }

    #[test]
    fn output_reader_and_derived_key_zeroize() {
        let mut h = Hasher::new_derive_key("ctx");
        h.update(b"secret material");
        let mut r = h.finalize_xof();
        r.zeroize();
        assert_eq!(r.out.input_cv, [0; 8]);
        assert_eq!(r.out.block, [0; 16]);
        let mut k = h.finalize();
        assert_ne!(k.0, [0; KEY_LEN]);
        k.zeroize();
        assert_eq!(k.0, [0; KEY_LEN]);
    }

    /// zeroize() is called on drop, checked by call counts (memory is never read after drop)
    #[test]
    fn drop_calls_zeroize_only_in_secret_modes() {
        use zeroize_hook::count;
        let c = |n| count(n);

        // keyed Hasher: Hasher's zeroize is called
        let before = c("Hasher");
        let mut h = Hasher::new_keyed(&[1u8; KEY_LEN]);
        h.update(&[2u8; 3000]);
        drop(h);
        assert_eq!(c("Hasher"), before + 1);

        // plain Hasher: not called
        let before = c("Hasher");
        let mut h = Hasher::new();
        h.update(&[2u8; 3000]);
        drop(h);
        assert_eq!(c("Hasher"), before);

        // key derivation: the intermediate Hasher and the resulting DerivedKey are wiped
        let (bh, bk) = (c("Hasher"), c("DerivedKey"));
        let k = derive_key("ctx", b"material");
        assert!(c("Hasher") >= bh + 2); // one for the context, one for the material
        drop(k);
        assert_eq!(c("DerivedKey"), bk + 1);

        // keyed, SIMD subtree path (8 chunks): Output and the work Vec
        let (bo, bw) = (c("Output"), c("Wipe"));
        let _ = keyed_hash(&[3u8; KEY_LEN], &[4u8; 8192]);
        assert!(c("Output") > bo && c("Wipe") > bw);
        // keyed, single-chunk path: ChunkState and Output
        let (bo, bc) = (c("Output"), c("ChunkState"));
        let _ = keyed_hash(&[3u8; KEY_LEN], &[4u8; 500]);
        assert!(c("Output") > bo && c("ChunkState") > bc);
        // keyed, batched (hash_many path): the work Vec
        let bw = c("Wipe");
        let _ = keyed_hash_many(&[3u8; KEY_LEN], &[b"a".as_slice(), b"b"]);
        assert!(c("Wipe") > bw);

        // plain hashing calls nothing (for speed)
        let (bo, bc, bw, bh) = (c("Output"), c("ChunkState"), c("Wipe"), c("Hasher"));
        let _ = hash(&[4u8; 8192]);
        let _ = hash_many(&[b"a".as_slice(), b"b"]);
        assert_eq!((c("Output"), c("ChunkState"), c("Wipe"), c("Hasher")), (bo, bc, bw, bh));
    }

    #[test]
    fn derived_key_vec_drop_and_zeroize() {
        use zeroize_hook::count;
        let before = count("DerivedKeyVec");
        let k = derive_key_long("ctx", b"material", 200);
        assert_eq!(k.len(), 200);
        let k2 = k.clone();
        drop(k);
        drop(k2);
        assert_eq!(count("DerivedKeyVec"), before + 2); // each clone is wiped too
        let mut k = derive_key_long("ctx", b"material", 100);
        k.zeroize();
        assert!(k.is_empty());
    }

    #[test]
    #[should_panic(expected = "cannot use DeriveKeyHasher after zeroize()")]
    fn derive_hasher_long_after_zeroize_panics() {
        let mut h = DeriveKeyHasher::new("ctx");
        h.zeroize();
        let _ = h.finalize_long(100);
    }

    #[test]
    #[should_panic(expected = "key length must not be 0")]
    fn derive_key_long_zero_len_panics() {
        let _ = derive_key_long("ctx", b"m", 0);
    }

    #[test]
    #[should_panic(expected = "at most 4096 bytes")]
    fn derive_key_long_too_long_panics() {
        let _ = derive_key_long("ctx", b"m", MAX_DERIVED_KEY_LEN + 1);
    }

    #[test]
    #[should_panic(expected = "cannot use Hasher after zeroize()")]
    fn hasher_update_after_zeroize_panics() {
        let mut h = Hasher::new_keyed(&[1u8; KEY_LEN]);
        h.zeroize();
        h.update(b"x");
    }

    #[test]
    #[should_panic(expected = "cannot use Hasher after zeroize()")]
    fn hasher_finalize_after_zeroize_panics() {
        let mut h = Hasher::new();
        h.zeroize();
        let _ = h.finalize();
    }

    #[test]
    #[should_panic(expected = "cannot use DeriveKeyHasher after zeroize()")]
    fn derive_hasher_after_zeroize_panics() {
        let mut h = DeriveKeyHasher::new("ctx");
        h.zeroize();
        let _ = h.finalize();
    }

    #[test]
    #[should_panic(expected = "cannot use OutputReader after zeroize()")]
    fn reader_after_zeroize_panics() {
        let mut r = Hasher::new_keyed(&[1u8; KEY_LEN]).finalize_xof();
        r.zeroize();
        r.fill(&mut [0u8; 8]);
    }

    /// The work Vec in keyed mode is wiped too (Wipe)
    #[test]
    fn wipe_vec_only_in_secret_mode() {
        let w = Wipe::new(vec![[1u64; 8]; 4], true);
        assert_eq!(w.len(), 4);
        drop(w);
        assert!(is_secret(KEYED_HASH) && is_secret(DERIVE_KEY_CONTEXT) && is_secret(DERIVE_KEY_MATERIAL));
        assert!(!is_secret(0) && !is_secret(CHUNK_START | CHUNK_END | ROOT | PARENT));
    }

    #[test]
    fn left_split() {
        assert_eq!(left_chunks(2), 1);
        assert_eq!(left_chunks(3), 2);
        assert_eq!(left_chunks(4), 2);
        assert_eq!(left_chunks(5), 4);
        assert_eq!(left_chunks(8), 4);
        assert_eq!(left_chunks(9), 8);
    }
}
