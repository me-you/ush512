//! An independent, word-size-generic reference implementation written from SPEC.md.
//!
//! The same code is instantiated twice:
//!
//! - with USH-512's parameters (64-bit words, rotations 32/24/16/63, 12 rounds, SHA-512 IV,
//!   counter in word 12 and `VERSION` in word 13), and compared with the `ush512` crate;
//! - with BLAKE3's parameters (32-bit words, rotations 16/12/8/7, 7 rounds, SHA-256 IV, a 64-bit
//!   counter split over words 12 and 13), and compared with the official `blake3` crate.
//!
//! Both must agree in every mode (hash, keyed hash, key derivation, extendable output). This checks
//! that USH-512 is BLAKE3's structure with wider words, as SPEC.md section 7 states, and gives a
//! second implementation of USH-512 that shares no code with the crate (none of its tree, chunk,
//! SIMD or streaming code). It is written for clarity, not speed: the tree is built recursively
//! exactly as SPEC.md section 4.3 describes.

macro_rules! reference {
    (
        $name:ident,
        word: $w:ty,
        rot: [$r1:expr, $r2:expr, $r3:expr, $r4:expr],
        rounds: $rounds:expr,
        iv: $iv:expr,
        counter_words: $cw:expr $(,)?
    ) => {
        mod $name {
            type W = $w;
            const WB: usize = std::mem::size_of::<W>();
            pub const BLOCK_LEN: usize = 16 * WB;
            pub const KEY_LEN: usize = 8 * WB;
            pub const OUT_LEN: usize = 8 * WB;
            const CHUNK_LEN: usize = 1024;
            const IV: [W; 8] = $iv;

            const CHUNK_START: W = 1;
            const CHUNK_END: W = 2;
            const PARENT: W = 4;
            const ROOT: W = 8;
            const KEYED_HASH: W = 16;
            const DERIVE_KEY_CONTEXT: W = 32;
            const DERIVE_KEY_MATERIAL: W = 64;

            const P: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

            fn g(v: &mut [W; 16], a: usize, b: usize, c: usize, d: usize, x: W, y: W) {
                v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
                v[d] = (v[d] ^ v[a]).rotate_right($r1);
                v[c] = v[c].wrapping_add(v[d]);
                v[b] = (v[b] ^ v[c]).rotate_right($r2);
                v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
                v[d] = (v[d] ^ v[a]).rotate_right($r3);
                v[c] = v[c].wrapping_add(v[d]);
                v[b] = (v[b] ^ v[c]).rotate_right($r4);
            }

            fn compress(h: &[W; 8], block: &[W; 16], counter: u64, block_len: W, flags: W) -> [W; 16] {
                let (c0, c1): (W, W) = $cw(counter);
                let mut v = [
                    h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], IV[0], IV[1], IV[2], IV[3], c0, c1, block_len,
                    flags,
                ];
                let mut m = *block;
                for r in 0..$rounds {
                    g(&mut v, 0, 4, 8, 12, m[0], m[1]);
                    g(&mut v, 1, 5, 9, 13, m[2], m[3]);
                    g(&mut v, 2, 6, 10, 14, m[4], m[5]);
                    g(&mut v, 3, 7, 11, 15, m[6], m[7]);
                    g(&mut v, 0, 5, 10, 15, m[8], m[9]);
                    g(&mut v, 1, 6, 11, 12, m[10], m[11]);
                    g(&mut v, 2, 7, 8, 13, m[12], m[13]);
                    g(&mut v, 3, 4, 9, 14, m[14], m[15]);
                    if r + 1 < $rounds {
                        m = std::array::from_fn(|i| m[P[i]]);
                    }
                }
                for i in 0..8 {
                    v[i] ^= v[i + 8];
                    v[i + 8] ^= h[i];
                }
                v
            }

            /// Little-endian words of up to `N * WB` bytes, zero-padded
            fn words<const N: usize>(bytes: &[u8]) -> [W; N] {
                let mut padded = vec![0u8; N * WB];
                padded[..bytes.len()].copy_from_slice(bytes);
                std::array::from_fn(|i| W::from_le_bytes(padded[i * WB..(i + 1) * WB].try_into().unwrap()))
            }

            /// The inputs of a node's last compression, before ROOT is (or is not) added
            struct Node {
                h: [W; 8],
                m: [W; 16],
                counter: u64,
                block_len: W,
                flags: W,
            }

            impl Node {
                fn cv(&self) -> [W; 8] {
                    let v = compress(&self.h, &self.m, self.counter, self.block_len, self.flags);
                    v[..8].try_into().unwrap()
                }

                fn output(&self, len: usize) -> Vec<u8> {
                    let mut out = Vec::new();
                    let mut i = 0u64;
                    while out.len() < len {
                        let v = compress(&self.h, &self.m, i, self.block_len, self.flags | ROOT);
                        out.extend(v.iter().flat_map(|w| w.to_le_bytes()));
                        i += 1;
                    }
                    out.truncate(len);
                    out
                }
            }

            /// One chunk (SPEC 4.1): every block but the last is compressed here
            fn chunk(input: &[u8], key: &[W; 8], counter: u64, mode: W) -> Node {
                let blocks: Vec<&[u8]> = if input.is_empty() {
                    vec![&[][..]]
                } else {
                    input.chunks(BLOCK_LEN).collect()
                };
                let mut h = *key;
                let last = blocks.len() - 1;
                for (i, b) in blocks.iter().enumerate() {
                    let mut flags = mode;
                    if i == 0 {
                        flags |= CHUNK_START;
                    }
                    if i == last {
                        flags |= CHUNK_END;
                        return Node {
                            h,
                            m: words(b),
                            counter,
                            block_len: b.len() as W,
                            flags,
                        };
                    }
                    h = compress(&h, &words(b), counter, b.len() as W, flags)[..8]
                        .try_into()
                        .unwrap();
                }
                unreachable!()
            }

            /// SPEC 4.3: the left subtree holds the largest power of two strictly less than n chunks
            fn tree(input: &[u8], key: &[W; 8], counter: u64, mode: W) -> Node {
                let n = input.len().div_ceil(CHUNK_LEN).max(1);
                if n == 1 {
                    return chunk(input, key, counter, mode);
                }
                let left = 1usize << (usize::BITS - 1 - (n - 1).leading_zeros());
                let (l, r) = input.split_at(left * CHUNK_LEN);
                let lcv = tree(l, key, counter, mode).cv();
                let rcv = tree(r, key, counter + left as u64, mode).cv();
                let mut m = [0 as W; 16];
                m[..8].copy_from_slice(&lcv);
                m[8..].copy_from_slice(&rcv);
                Node {
                    h: *key,
                    m,
                    counter: 0,
                    block_len: BLOCK_LEN as W,
                    flags: mode | PARENT,
                }
            }

            pub fn hash(input: &[u8], len: usize) -> Vec<u8> {
                tree(input, &IV, 0, 0).output(len)
            }

            pub fn keyed_hash(key: &[u8], input: &[u8], len: usize) -> Vec<u8> {
                assert_eq!(key.len(), KEY_LEN);
                tree(input, &words(key), 0, KEYED_HASH).output(len)
            }

            pub fn derive_key(context: &str, material: &[u8], len: usize) -> Vec<u8> {
                let ctx_key = tree(context.as_bytes(), &IV, 0, DERIVE_KEY_CONTEXT).output(KEY_LEN);
                tree(material, &words(&ctx_key), 0, DERIVE_KEY_MATERIAL).output(len)
            }
        }
    };
}

reference!(
    ush,
    word: u64,
    rot: [32, 24, 16, 63],
    rounds: 12,
    iv: [
        0x6a09e667f3bcc908,
        0xbb67ae8584caa73b,
        0x3c6ef372fe94f82b,
        0xa54ff53a5f1d36f1,
        0x510e527fade682d1,
        0x9b05688c2b3e6c1f,
        0x1f83d9abfb41bd6b,
        0x5be0cd19137e2179,
    ],
    counter_words: |c: u64| (c, 1u64), // word 13 = VERSION
);

reference!(
    blake3_ref,
    word: u32,
    rot: [16, 12, 8, 7],
    rounds: 7,
    iv: [0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19],
    counter_words: |c: u64| (c as u32, (c >> 32) as u32),
);

/// Block, chunk and tree boundaries for both block sizes (64 and 128 bytes), and odd tree shapes
const LENGTHS: &[usize] = &[
    0, 1, 63, 64, 65, 127, 128, 129, 1000, 1023, 1024, 1025, 2047, 2048, 2049, 3072, 3073, 4096, 4097, 5120, 7168,
    8192, 8193, 16383, 16384, 31745, 65536, 100_000, 102_400, 300_000,
];
/// Longer than one root block for both (64 and 128 bytes) and not a multiple of either
const XOF_LEN: usize = 333;

fn input(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[test]
fn reference_matches_ush512_in_every_mode() {
    let key: [u8; 64] = std::array::from_fn(|i| i as u8);
    let ctx = "USH-512 reference test";
    for &len in LENGTHS {
        let d = input(len);
        assert_eq!(
            ush::hash(&d, ush::OUT_LEN),
            ush512::hash(&d).as_bytes(),
            "hash, {len} B"
        );
        assert_eq!(
            ush::keyed_hash(&key, &d, ush::OUT_LEN),
            ush512::keyed_hash(&key, &d).as_bytes(),
            "keyed, {len} B"
        );
        assert_eq!(
            ush::derive_key(ctx, &d, ush::KEY_LEN),
            ush512::derive_key(ctx, &d).as_bytes(),
            "derive, {len} B"
        );

        let mut x = vec![0u8; XOF_LEN];
        let mut h = ush512::Hasher::new();
        h.update(&d);
        h.finalize_xof().fill(&mut x);
        assert_eq!(ush::hash(&d, XOF_LEN), x, "xof, {len} B");
        assert_eq!(
            ush::derive_key(ctx, &d, XOF_LEN),
            ush512::derive_key_long(ctx, &d, XOF_LEN).as_bytes(),
            "derive_key_long, {len} B"
        );
    }
    assert_eq!(ush::BLOCK_LEN, 128);
}

#[test]
fn reference_with_blake3_parameters_matches_official_blake3() {
    let key: [u8; 32] = std::array::from_fn(|i| i as u8);
    let ctx = "USH-512 reference test";
    for &len in LENGTHS {
        let d = input(len);
        assert_eq!(
            blake3_ref::hash(&d, blake3_ref::OUT_LEN),
            blake3::hash(&d).as_bytes(),
            "hash, {len} B"
        );
        assert_eq!(
            blake3_ref::keyed_hash(&key, &d, blake3_ref::OUT_LEN),
            blake3::keyed_hash(&key, &d).as_bytes(),
            "keyed, {len} B"
        );
        assert_eq!(
            blake3_ref::derive_key(ctx, &d, blake3_ref::KEY_LEN),
            blake3::derive_key(ctx, &d),
            "derive, {len} B"
        );

        let mut x = vec![0u8; XOF_LEN];
        blake3::Hasher::new().update(&d).finalize_xof().fill(&mut x);
        assert_eq!(blake3_ref::hash(&d, XOF_LEN), x, "xof, {len} B");
        let mut x = vec![0u8; XOF_LEN];
        blake3::Hasher::new_derive_key(ctx)
            .update(&d)
            .finalize_xof()
            .fill(&mut x);
        assert_eq!(blake3_ref::derive_key(ctx, &d, XOF_LEN), x, "derive xof, {len} B");
    }
    assert_eq!(blake3_ref::BLOCK_LEN, 64);
}
