//! Checks against fixed test vectors (that the specification has not changed).
//! If you change the specification on purpose, bump VERSION first and then regenerate vectors.txt.

const CONTEXT: &str = "USH-512 2026-11 test vectors";

fn base16(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn vectors() {
    let key: [u8; 64] = core::array::from_fn(|i| i as u8);
    let text = include_str!("vectors.txt");
    let mut count = 0;
    for line in text.lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let n: usize = f[0].parse().unwrap();
        let d: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
        assert_eq!(ush512::hash(&d).to_base16(), f[1], "hash len {n}");
        assert_eq!(ush512::keyed_hash(&key, &d).to_base16(), f[2], "keyed len {n}");
        assert_eq!(
            base16(ush512::derive_key(CONTEXT, &d).as_bytes()),
            f[3],
            "derive len {n}"
        );
        count += 1;
    }
    assert!(count > 30);
}
