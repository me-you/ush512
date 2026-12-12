//! Checks that every backend available on this CPU gives results identical to the bit
//! to the non-SIMD reference implementation (the streaming Hasher).

use ush512::backend::{self, Backend};
use ush512::{Hasher, KEY_LEN};

/// Reference: the streaming Hasher is a straightforward implementation without SIMD
fn reference(data: &[u8]) -> ush512::Hash {
    let mut h = Hasher::new();
    h.update(data);
    h.finalize()
}

fn reference_keyed(key: &[u8; KEY_LEN], data: &[u8]) -> ush512::Hash {
    let mut h = Hasher::new_keyed(key);
    h.update(data);
    h.finalize()
}

fn input(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| ((i * 7 + seed as usize * 13) % 251) as u8).collect()
}

const LENS: &[usize] = &[
    0,
    1,
    64,
    127,
    128,
    129,
    1023,
    1024,
    1025,
    2048,
    2049,
    3000,
    4096,
    4097,
    8192,
    15000,
    16384,
    32768,
    65536,
    65537,
    100_000,
    131_072,
    262_145,
    1 << 20,
];

#[test]
fn print_backends() {
    println!(
        "detected: {}  available: {:?}",
        backend::detected(),
        backend::available()
    );
    assert!(backend::available().contains(&Backend::Portable));
    assert!(backend::available().contains(&backend::detected()));
}

#[test]
fn unavailable_backend_is_refused() {
    for b in Backend::ALL {
        assert_eq!(backend::hash_with(b, b"x").is_some(), b.is_available());
    }
}

#[test]
fn every_backend_matches_reference() {
    for b in backend::available() {
        for &n in LENS {
            let d = input(n, 1);
            assert_eq!(backend::hash_with(b, &d).unwrap(), reference(&d), "{b} len {n}");
        }
    }
}

#[test]
fn every_backend_keyed_matches_reference() {
    let key: [u8; KEY_LEN] = core::array::from_fn(|i| (i * 3) as u8);
    for b in backend::available() {
        for &n in LENS {
            let d = input(n, 2);
            assert_eq!(
                backend::keyed_hash_with(b, &key, &d).unwrap(),
                reference_keyed(&key, &d),
                "{b} len {n}"
            );
        }
    }
}

#[test]
fn every_backend_hash_many_matches_reference() {
    // include varied lengths and counts that are not a multiple of the lane count
    let mut sizes = Vec::new();
    for i in 0..203usize {
        sizes.push((i * 37) % 1100); // 0..1099 (a few exceed one chunk)
    }
    sizes.extend([0, 1024, 1025, 5000, 70_000]);
    let data: Vec<Vec<u8>> = sizes.iter().enumerate().map(|(i, &n)| input(n, i as u8)).collect();
    let refs: Vec<&[u8]> = data.iter().map(|d| d.as_slice()).collect();
    let expected: Vec<_> = refs.iter().map(|d| reference(d)).collect();
    for b in backend::available() {
        for take in [0usize, 1, 2, 3, 7, 8, 9, 17, refs.len()] {
            let got = backend::hash_many_with(b, &refs[..take]).unwrap();
            assert_eq!(got, expected[..take], "{b} take {take}");
        }
    }
    assert_eq!(ush512::hash_many(&refs), expected);
    let key = [5u8; KEY_LEN];
    let ek: Vec<_> = refs.iter().map(|d| reference_keyed(&key, d)).collect();
    assert_eq!(ush512::keyed_hash_many(&key, &refs), ek);
}

/// Compare many pseudo-random lengths and contents
#[test]
fn every_backend_random_fuzz() {
    let mut x: u64 = 0x9e3779b97f4a7c15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..300 {
        let n = (next() % 20_000) as usize;
        let d: Vec<u8> = (0..n).map(|_| next() as u8).collect();
        let r = reference(&d);
        for b in backend::available() {
            assert_eq!(backend::hash_with(b, &d).unwrap(), r, "{b} len {n}");
        }
    }
}
