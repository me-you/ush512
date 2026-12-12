//! Behaviour of the public API of the key-handling types
use ush512::{derive_key, derive_key_long, DeriveKeyHasher, DerivedKey, DerivedKeyVec, Hasher, KEY_LEN};
use zeroize::{Zeroize, ZeroizeOnDrop};

fn assert_zeroize_on_drop<T: ZeroizeOnDrop>() {}

#[test]
fn types_zeroize_on_drop() {
    assert_zeroize_on_drop::<Hasher>();
    assert_zeroize_on_drop::<ush512::OutputReader>();
    assert_zeroize_on_drop::<DerivedKey>();
    assert_zeroize_on_drop::<DeriveKeyHasher>();
    assert_zeroize_on_drop::<DerivedKeyVec>();
}

#[test]
fn derived_key_api() {
    let k1 = derive_key("app ctx", b"material");
    let mut h: DeriveKeyHasher = Hasher::new_derive_key("app ctx");
    h.update(b"mate").update(b"rial");
    let k2: DerivedKey = h.finalize(); // finalize in key derivation only returns a DerivedKey
    assert_eq!(k1, k2);
    let mut long = [0u8; 100];
    h.finalize_xof().fill(&mut long); // longer keys via extendable output (first 64 bytes are the same)
    assert_eq!(&long[..64], k1.as_bytes());
    assert_eq!(DeriveKeyHasher::new("app ctx").update(b"material").finalize(), k1);
    assert_ne!(k1, derive_key("app ctx", b"other"));
    assert_eq!(k1.as_bytes().len(), KEY_LEN);
    // Debug does not show the contents
    let dbg = format!("{k1:?}");
    assert!(!dbg.contains(&format!("{:?}", k1.as_bytes()[0..4].to_vec())));
    assert_eq!(dbg, "DerivedKey(<redacted>)");
    // clones are independent
    let mut k3 = k1.clone();
    k3.zeroize();
    assert_eq!(k3.as_bytes(), &[0u8; KEY_LEN]);
    assert_ne!(k1.as_bytes(), &[0u8; KEY_LEN]);
}

#[test]
fn hasher_clone_is_independent() {
    let mut a = Hasher::new_keyed(&[1u8; KEY_LEN]);
    a.update(b"common prefix ");
    let mut b = a.clone();
    a.update(b"A");
    b.update(b"B");
    assert_ne!(a.finalize(), b.finalize());
    let mut c = a.clone();
    c.zeroize();
    // the original is not affected
    let mut r = Hasher::new_keyed(&[1u8; KEY_LEN]);
    r.update(b"common prefix A");
    assert_eq!(a.finalize(), r.finalize());
}

#[test]
fn derived_key_vec_api() {
    let short = derive_key("app ctx", b"material");
    for len in [1usize, 32, 63, 64, 65, 127, 128, 129, 300, 4095, 4096] {
        let k = derive_key_long("app ctx", b"material", len);
        assert_eq!(k.len(), len);
        // equals the extendable output
        let mut buf = vec![0u8; len];
        let mut h = DeriveKeyHasher::new("app ctx");
        h.update(b"material");
        h.finalize_xof().fill(&mut buf);
        assert_eq!(k.as_bytes(), &buf[..]);
        assert_eq!(h.finalize_long(len), k);
        // the first 64 bytes equal derive_key
        let n = len.min(64);
        assert_eq!(&k.as_bytes()[..n], &short.as_bytes()[..n]);
    }
    let a = derive_key_long("app ctx", b"material", 100);
    assert_ne!(a, derive_key_long("app ctx", b"material", 101)); // a different length gives a different value
    assert_ne!(a, derive_key_long("app ctx", b"other", 100));
    let dbg = format!("{a:?}");
    assert_eq!(dbg, "DerivedKeyVec(<redacted>)");
    assert_eq!(
        derive_key_long("app ctx", b"m", ush512::MAX_DERIVED_KEY_LEN).len(),
        4096
    ); // exactly the maximum is allowed
}
