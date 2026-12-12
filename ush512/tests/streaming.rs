//! Streaming (`Hasher`, `DeriveKeyHasher`) must equal the one-shot functions for every way of
//! splitting the input: `update` hashes whole subtrees of large inputs with SIMD and threads, and
//! merges the chaining-value stack lazily, so split points at and around subtree boundaries matter.

use ush512::{DeriveKeyHasher, Hasher};

const C: usize = ush512::CHUNK_LEN;

fn input(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8 ^ (i >> 11) as u8).collect()
}

/// Lengths around block, chunk and power-of-two subtree boundaries, and odd tree shapes
fn lengths() -> Vec<usize> {
    let mut v = vec![0, 1, 127, 128, 129, C - 1, C, C + 1, 3 * C, 5 * C + 17, 31 * C + 1000];
    for k in 1..=11 {
        let p = C << k;
        v.extend([p - 1, p, p + 1, p + C, p + C + 1]);
    }
    v.push(1_234_567);
    v
}

/// Split patterns: piece sizes, cycled. 0 = everything in one call.
const PATTERNS: &[&[usize]] = &[
    &[0],
    &[1],
    &[7],
    &[C],
    &[C + 1],
    &[2 * C],
    &[64 * C],
    &[64 * C + 1],
    &[100, 5000, C, 1],
    &[1, 2 * C - 1],
    &[300 * C],
];

fn feed(len: usize, data: &[u8], pattern: &[usize], mut f: impl FnMut(&[u8])) {
    if pattern == [0] {
        f(data);
        return;
    }
    let mut pos = 0;
    for &n in pattern.iter().cycle() {
        if pos >= len {
            break;
        }
        let end = (pos + n).min(len);
        f(&data[pos..end]);
        pos = end;
    }
}

/// Deterministic pseudo-random split points
fn random_pieces(len: usize, seed: u64) -> Vec<usize> {
    let mut x = seed | 1;
    let mut v = Vec::new();
    let mut total = 0;
    while total < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let n = match x % 4 {
            0 => (x >> 8) as usize % 200,
            1 => (x >> 8) as usize % (3 * C),
            2 => C << ((x >> 8) % 8),
            _ => ((x >> 8) as usize % (300 * C)) + 1,
        }
        .max(1);
        v.push(n);
        total += n;
    }
    v
}

#[test]
fn plain_streaming_equals_one_shot() {
    for len in lengths() {
        let d = input(len);
        let want = ush512::hash(&d);
        assert_eq!(ush512::hash_with_threads(&d, 1), want, "hash_with_threads(1), {len} B");
        assert_eq!(ush512::hash_with_threads(&d, 3), want, "hash_with_threads(3), {len} B");
        let mut patterns: Vec<Vec<usize>> = PATTERNS.iter().map(|p| p.to_vec()).collect();
        patterns.push(random_pieces(len, len as u64 + 1));
        for p in &patterns {
            let mut h = Hasher::new();
            feed(len, &d, p, |x| {
                h.update(x);
            });
            assert_eq!(h.finalize(), want, "{len} B, pieces {p:?}");

            let mut h = Hasher::new();
            feed(len, &d, p, |x| {
                h.update_with_threads(x, 4);
            });
            assert_eq!(h.finalize(), want, "{len} B, 4 threads, pieces {p:?}");
        }
    }
}

#[test]
fn keyed_and_derive_key_streaming_equal_one_shot() {
    let key: [u8; 64] = std::array::from_fn(|i| (i * 3) as u8);
    for len in lengths() {
        let d = input(len);
        let want = ush512::keyed_hash(&key, &d);
        assert_eq!(ush512::keyed_hash_with_threads(&key, &d, 1), want, "{len} B");
        let want_dk = ush512::derive_key("streaming test", &d);
        for p in [&[0usize][..], &[C + 1], &[64 * C], &random_pieces(len, 7)] {
            let mut h = Hasher::new_keyed(&key);
            feed(len, &d, p, |x| {
                h.update_with_threads(x, 2);
            });
            assert_eq!(h.finalize(), want, "keyed, {len} B, pieces {p:?}");

            let mut h = DeriveKeyHasher::new("streaming test");
            feed(len, &d, p, |x| {
                h.update(x);
            });
            assert_eq!(h.finalize(), want_dk, "derive_key, {len} B, pieces {p:?}");
        }
    }
}

#[test]
fn finalize_midway_and_extended_output() {
    // finalize does not consume the hasher; each prefix gives the hash of that prefix
    let d = input(72 * C + 5);
    let mut h = Hasher::new();
    let mut pos = 0;
    for n in [C, C, 2 * C, 4 * C, 64 * C - 1, 1, 5] {
        h.update(&d[pos..pos + n]);
        pos += n;
        assert_eq!(h.finalize(), ush512::hash(&d[..pos]), "prefix {pos} B");
        // A clone continues independently
        let mut c = h.clone();
        c.update(b"tail");
        let mut e = d[..pos].to_vec();
        e.extend_from_slice(b"tail");
        assert_eq!(c.finalize(), ush512::hash(&e));
    }

    // Extended output does not depend on how the input was split, including at the exact
    // subtree boundary where the root is a parent built from the last two stack entries
    for len in [2 * C, 64 * C, 128 * C, 128 * C + 1] {
        let d = input(len);
        let mut one = Hasher::new();
        one.update(&d);
        let mut a = vec![0u8; 777];
        one.finalize_xof().fill(&mut a);
        let mut split = Hasher::new();
        for piece in d.chunks(1000) {
            split.update(piece);
        }
        let mut b = vec![0u8; 777];
        split.finalize_xof().fill(&mut b);
        assert_eq!(a, b, "{len} B");
        assert_eq!(&a[..64], ush512::hash(&d).as_bytes());
    }
}
