use ush512::*;

const LENS: &[usize] = &[
    0,
    1,
    2,
    7,
    8,
    63,
    64,
    127,
    128,
    129,
    255,
    256,
    1023,
    1024,
    1025,
    2047,
    2048,
    2049,
    3072,
    3073,
    4096,
    4097,
    5120,
    7168,
    8192,
    8193,
    16384,
    31744,
    65535,
    65536,
    65537,
    102400,
    262144 + 77,
    1 << 20,
];

fn input(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

/// Streaming (byte by byte, and in random steps) equals one-shot (parallel)
#[test]
fn streaming_equals_oneshot() {
    for &n in LENS {
        let data = input(n);
        let one = hash(&data);
        let mut h = Hasher::new();
        h.update(&data);
        assert_eq!(h.finalize(), one, "len {n}");
        let mut h = Hasher::new();
        let mut i = 0;
        let mut step = 1;
        while i < n {
            let e = (i + step).min(n);
            h.update(&data[i..e]);
            i = e;
            step = step * 7 % 1500 + 1;
        }
        assert_eq!(h.finalize(), one, "len {n} chunked");
    }
}

#[test]
fn keyed_streaming_equals_oneshot() {
    let key = [7u8; KEY_LEN];
    for &n in LENS {
        let data = input(n);
        let mut h = Hasher::new_keyed(&key);
        h.update(&data);
        assert_eq!(h.finalize(), keyed_hash(&key, &data), "len {n}");
    }
}

#[test]
fn modes_are_separated() {
    let d = b"same input";
    let a = hash(d);
    let b = keyed_hash(&[0u8; KEY_LEN], d);
    let c = derive_key("ctx", d);
    assert_ne!(a, b);
    assert_ne!(a.as_bytes(), c.as_bytes());
    assert_ne!(b.as_bytes(), c.as_bytes());
    assert_ne!(derive_key("ctx1", d), derive_key("ctx2", d));
}

#[test]
fn xof_prefix_and_seek() {
    let data = input(5000);
    let mut h = Hasher::new();
    h.update(&data);
    let mut long = [0u8; 300];
    h.finalize_xof().fill(&mut long);
    assert_eq!(&long[..64], hash(&data).as_bytes());
    // reading in pieces gives the same result
    let mut r = h.finalize_xof();
    let mut parts = Vec::new();
    for sz in [1usize, 63, 70, 100, 66] {
        let mut b = vec![0u8; sz];
        r.fill(&mut b);
        parts.extend(b);
    }
    assert_eq!(parts, long);
}

#[test]
fn base16_roundtrip() {
    let h = hash(b"base16");
    let s = h.to_base16();
    assert_eq!(s.len(), 128);
    assert!(s.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(Hash::from_base16(&s).unwrap(), h);
    assert_eq!(Hash::from_base16(&s.to_uppercase()).unwrap(), h);
    assert!(Hash::from_base16(&s[1..]).is_none());
}

/// `parse::<Hash>()` accepts base62 (86) and base16 (128); Display / Debug use base62
#[test]
fn parse_and_display() {
    let h = hash(b"parse");
    assert_eq!(h.to_string(), h.to_base62());
    assert_eq!(format!("{h:?}"), format!("Hash({})", h.to_base62()));
    assert_eq!(h.to_string().parse::<Hash>(), Ok(h));
    assert_eq!(h.to_base16().parse::<Hash>(), Ok(h));
    assert_eq!(h.to_base16().to_uppercase().parse::<Hash>(), Ok(h));
    for bad in [
        "",
        "abc",
        &h.to_base62()[1..],
        &h.to_base16()[1..],
        &"z".repeat(86),
        &"g".repeat(128),
    ] {
        assert_eq!(bad.parse::<Hash>(), Err(ParseError), "{bad}");
    }
    let e: Box<dyn std::error::Error> = Box::new(ParseError);
    assert!(e.to_string().contains("86 base62 or 128 base16"));
}

/// Avalanche: flipping one input bit changes about half of the output (256 bits)
#[test]
fn avalanche() {
    for &n in &[1usize, 64, 128, 1024, 1025, 4096] {
        let base = input(n);
        let h0 = hash(&base);
        let mut total = 0u64;
        let mut min = 512u32;
        let mut max = 0u32;
        let mut cnt = 0u64;
        for bit in (0..n * 8).step_by(((n * 8) / 256).max(1)) {
            let mut d = base.clone();
            d[bit / 8] ^= 1 << (bit % 8);
            let h1 = hash(&d);
            let diff: u32 = h0
                .as_bytes()
                .iter()
                .zip(h1.as_bytes())
                .map(|(a, b)| (a ^ b).count_ones())
                .sum();
            total += diff as u64;
            min = min.min(diff);
            max = max.max(diff);
            cnt += 1;
        }
        let avg = total as f64 / cnt as f64;
        assert!((avg - 256.0).abs() < 6.0, "len {n}: avg {avg}");
        assert!(min > 190 && max < 322, "len {n}: min {min} max {max}");
    }
}

/// Output bit bias: over many inputs each bit is 1 with probability ≈ 0.5
#[test]
fn bit_balance() {
    let n = 20000u32;
    let mut ones = [0u32; 512];
    for i in 0..n {
        let h = hash(&i.to_le_bytes());
        for (j, b) in h.as_bytes().iter().enumerate() {
            for k in 0..8 {
                ones[j * 8 + k] += ((b >> k) & 1) as u32;
            }
        }
    }
    // expected 10000, standard deviation ≈ 70.7 → ±5σ
    for (i, &c) in ones.iter().enumerate() {
        assert!((c as i64 - 10000).abs() < 354, "bit {i}: {c}");
    }
}

#[test]
fn base62_roundtrip_and_format() {
    for i in 0..2000u32 {
        let h = hash(&i.to_le_bytes());
        let s = h.to_base62();
        assert_eq!(s.len(), BASE62_LEN);
        assert!(s.bytes().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(Hash::from_base62(&s).unwrap(), h);
    }
    // edge values
    let zero = Hash::from([0u8; 64]);
    assert_eq!(zero.to_base62(), "0".repeat(86));
    let max = Hash::from([0xffu8; 64]);
    assert_eq!(Hash::from_base62(&max.to_base62()).unwrap(), max);
    // invalid input
    assert!(Hash::from_base62(&"0".repeat(85)).is_none());
    assert!(Hash::from_base62(&format!("{}-", "0".repeat(85))).is_none());
    assert!(Hash::from_base62(&"z".repeat(86)).is_none()); // exceeds 2^512
    assert_eq!(hash_base62(b"hello"), hash(b"hello").to_base62());
}

/// String order equals byte order (the alphabet is in ASCII order)
#[test]
fn base62_preserves_order() {
    let mut hs: Vec<Hash> = (0..3000u32).map(|i| hash(&i.to_be_bytes())).collect();
    let mut by_str = hs.clone();
    hs.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    by_str.sort_by_key(|h| h.to_base62());
    assert_eq!(hs, by_str);
}

/// Compare the fast base62 against a straightforward digit-by-digit implementation on many values
#[test]
fn base62_matches_naive_reference() {
    const A: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    fn naive(b: &[u8; 64]) -> String {
        let mut num = *b;
        let mut d = vec![0u8; 86];
        for x in d.iter_mut().rev() {
            let mut rem = 0u32;
            for y in num.iter_mut() {
                let cur = (rem << 8) | *y as u32;
                *y = (cur / 62) as u8;
                rem = cur % 62;
            }
            *x = A[rem as usize];
        }
        String::from_utf8(d).unwrap()
    }
    let mut x: u64 = 0x243f6a8885a308d3;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut cases: Vec<[u8; 64]> = vec![[0; 64], [0xff; 64]];
    for i in 0..64 {
        // edge values such as a single non-zero byte, or long runs of leading zeros
        let mut b = [0u8; 64];
        b[i] = 1;
        cases.push(b);
        let mut b = [0u8; 64];
        for v in b[i..].iter_mut() {
            *v = 0xff;
        }
        cases.push(b);
    }
    for _ in 0..20_000 {
        let mut b = [0u8; 64];
        for c in b.as_chunks_mut::<8>().0 {
            *c = next().to_le_bytes();
        }
        let z = (next() % 70) as usize; // number of leading zero bytes
        for v in b[..z.min(64)].iter_mut() {
            *v = 0;
        }
        cases.push(b);
    }
    for b in cases {
        let h = Hash::from(b);
        let s = h.to_base62();
        assert_eq!(s, naive(&b));
        assert_eq!(Hash::from_base62(&s).unwrap(), h);
        assert_eq!(Hash::from_base16(&h.to_base16()).unwrap(), h);
        assert_eq!(Hash::from_base16(&h.to_base16().to_uppercase()).unwrap(), h);
    }
    // 2^512 and above are rejected, 2^512-1 is accepted
    let max = Hash::from([0xff; 64]).to_base62();
    assert!(Hash::from_base62(&max).is_some());
    let mut over = max.into_bytes();
    let last = over.len() - 1;
    over[last] += 1; // increment the last digit (checked not to carry)
    let over = String::from_utf8(over).unwrap();
    assert!(over.bytes().all(|c| c.is_ascii_alphanumeric()));
    assert!(Hash::from_base62(&over).is_none());
    assert!(Hash::from_base16(&"g".repeat(128)).is_none());
}
