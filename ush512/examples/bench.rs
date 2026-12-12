//! cargo run --release --example bench
use std::hint::black_box;
use std::time::Instant;
use ush512::backend::{self, Backend};

/// Best of 5 runs (the figure the README reports), after one warm-up call.
/// Returns (µs per call, MB/s).
fn time<F: FnMut()>(bytes: usize, mut f: F) -> (f64, f64) {
    let iters = (64 * 1024 * 1024 / bytes.max(1)).clamp(3, 50_000);
    f();
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..iters {
            f();
        }
        best = best.min(t.elapsed().as_secs_f64());
    }
    (best / iters as f64 * 1e6, (bytes * iters) as f64 / best / 1e6)
}

fn compare() {
    use sha2::Digest as _;
    println!("■ Comparison with other hash functions (best of 5 runs)");
    println!("  BLAKE3(1T) = one thread with SIMD, BLAKE3(auto) = SIMD + rayon");
    println!("  USH-512(stream) = Hasher, one update call (SIMD, one thread), USH-512(auto) = hash(): SIMD + threads");
    for &size in &[64usize, 1024, 1024 * 1024, 64 * 1024 * 1024] {
        let d = vec![0x5Au8; size];
        let r = |f: &dyn Fn()| {
            let (us, mbps) = time(size, f);
            if size <= 1024 {
                format!("{us:.2}µs")
            } else {
                format!("{:.2}GB/s", mbps / 1000.0)
            }
        };
        println!(
            "{:>9} B  SHA-256={}  SHA-512={}  SHA3-512={}  BLAKE2b-512={}  BLAKE3(1T)={}  BLAKE3(auto)={}  USH-512(stream)={}  USH-512(auto)={}",
            size,
            r(&|| {
                black_box(sha2::Sha256::digest(black_box(&d)));
            }),
            r(&|| {
                black_box(sha2::Sha512::digest(black_box(&d)));
            }),
            r(&|| {
                black_box(sha3::Sha3_512::digest(black_box(&d)));
            }),
            r(&|| {
                black_box(blake2::Blake2b512::digest(black_box(&d)));
            }),
            r(&|| {
                black_box(blake3::hash(black_box(&d)));
            }),
            r(&|| {
                let mut h = blake3::Hasher::new();
                h.update_rayon(black_box(&d));
                black_box(h.finalize());
            }),
            r(&|| {
                let mut h = ush512::Hasher::new();
                h.update(black_box(&d));
                black_box(h.finalize());
            }),
            r(&|| {
                black_box(ush512::hash(black_box(&d)));
            }),
        );
    }
    println!();
}

fn main() {
    println!(
        "detected: {}  available: {:?}\n",
        backend::detected(),
        backend::available()
    );
    compare();
    if std::env::args().any(|a| a == "--compare") {
        return;
    }

    println!("■ One large input (with multithreading)");
    for &size in &[4 * 1024usize, 64 * 1024, 1024 * 1024, 64 * 1024 * 1024] {
        let data = vec![0xABu8; size];
        print!("{:>9} B ", size);
        for b in backend::available() {
            let (_, mbps) = time(size, || {
                black_box(backend::hash_with(b, black_box(&data)));
            });
            print!(" {}={:.0}MB/s", b, mbps);
        }
        let (_, s) = time(size, || {
            let mut h = ush512::Hasher::new();
            h.update(&data);
            black_box(h.finalize());
        });
        print!("  | Hasher (one update, 1 thread)={s:.0}MB/s");
        let (_, s3) = time(size, || {
            use sha3::Digest;
            black_box(sha3::Sha3_512::digest(&data));
        });
        println!("  | SHA3-512={s3:.0}MB/s");
    }

    println!("\n■ Many small inputs together (hash_many, 10,000 inputs)");
    for &msg in &[64usize, 256, 1024] {
        let data: Vec<Vec<u8>> = (0..10_000).map(|i| vec![i as u8; msg]).collect();
        let refs: Vec<&[u8]> = data.iter().map(|d| d.as_slice()).collect();
        let total = msg * refs.len();
        print!("{:>5} B × 10k ", msg);
        let (us1, _) = time(total, || {
            for d in &refs {
                black_box(backend::hash_with(Backend::Portable, d));
            }
        });
        print!(" one by one={:.2}µs/input", us1 / refs.len() as f64);
        for b in backend::available() {
            let (us, _) = time(total, || {
                black_box(backend::hash_many_with(b, black_box(&refs)));
            });
            print!("  {}={:.2}µs/input", b, us / refs.len() as f64);
        }
        println!();
    }
}
