//! Encoding speed: cargo run --release --example encoding_bench
use std::hint::black_box;
use std::time::Instant;
fn main() {
    let hs: Vec<_> = (0..200_000u32).map(|i| ush512::hash(&i.to_le_bytes())).collect();
    let per = |t: Instant| t.elapsed().as_secs_f64() * 1e6 / hs.len() as f64;
    let t = Instant::now();
    for h in &hs {
        black_box(black_box(h).to_base16());
    }
    println!("encode base16: {:.3}µs/item", per(t));
    let t = Instant::now();
    for h in &hs {
        black_box(black_box(h).to_base62());
    }
    println!("encode base62: {:.3}µs/item", per(t));
    let b16: Vec<_> = hs.iter().map(|h| h.to_base16()).collect();
    let b6: Vec<_> = hs.iter().map(|h| h.to_base62()).collect();
    let t = Instant::now();
    for s in &b16 {
        black_box(ush512::Hash::from_base16(black_box(s)));
    }
    println!("decode base16: {:.3}µs/item", per(t));
    let t = Instant::now();
    for s in &b6 {
        black_box(ush512::Hash::from_base62(black_box(s)));
    }
    println!("decode base62: {:.3}µs/item", per(t));
    let t = Instant::now();
    for i in 0..hs.len() as u32 {
        black_box(ush512::hash(black_box(&i.to_le_bytes())));
    }
    println!("hash(4B):      {:.3}µs/item", per(t));
}
