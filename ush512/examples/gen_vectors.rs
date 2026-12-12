//! Generates the test vectors: cargo run --release --example gen_vectors > tests/vectors.txt
//! Input bytes are i % 251. The key is 0..64; the key-derivation context is CONTEXT.
//! Format: length <TAB> hash <TAB> keyed_hash <TAB> derive_key

pub const CONTEXT: &str = "USH-512 2026-11 test vectors";
const LENS: &[usize] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 63, 64, 65, 127, 128, 129, 1023, 1024, 1025, 2048, 2049, 3072, 3073, 4096, 4097, 5120,
    5121, 6144, 6145, 7168, 7169, 8192, 8193, 16384, 31744, 102400,
];

fn base16(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let key: [u8; 64] = core::array::from_fn(|i| i as u8);
    for &n in LENS {
        let d: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
        println!(
            "{n}\t{}\t{}\t{}",
            ush512::hash(&d).to_base16(),
            ush512::keyed_hash(&key, &d).to_base16(),
            base16(ush512::derive_key(CONTEXT, &d).as_bytes()),
        );
    }
}
