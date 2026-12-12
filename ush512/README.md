# USH — Unified Scalable Hash

English | [日本語](README.ja.md)

USH-512, a fast 512-bit hash function. A Rust library and a command-line tool (`ushsum`).

```text
$ ushsum -s hello
7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq    ← 86 characters (default)
```

USH-512 follows the design of BLAKE3, widened to 64-bit words, a 1024-bit state and a 512-bit
output.

- **512-bit output** — aims at 256-bit collision resistance (SHA-256 and BLAKE3: 128-bit).
- **Fast** — picks AVX-512, AVX2 or NEON at run time and hashes large inputs on several threads.
  Faster than SHA-512, SHA3-512 and BLAKE2b-512 for large inputs (see the comparison below).
- **Short text form** — base62 `0-9A-Za-z`, 86 characters (in ASCII order, so string order equals
  byte order), or base16 `0-9a-f`, 128 characters.
- **Several modes** — plain hashing, keyed hashing (MAC), key derivation, extendable output and
  streaming, all from one function.
- **Keys are wiped** — keys and the state derived from them are zeroed when dropped.

> ⚠️ USH is an experimental cryptographic hash function that has not yet undergone independent
> cryptanalysis. Its security properties are design targets, not established guarantees. It is not
> recommended for security-critical production use until independently reviewed.
> Where a standardized hash function is required, use SHA-2, SHA-3 or BLAKE3.

## Design

| | BLAKE3 | USH-512 |
|---|---|---|
| Word | 32 bit | 64 bit |
| Internal state | 512 bit | 1024 bit |
| Chaining value / key | 256 bit | 512 bit |
| Block | 64 B | 128 B |
| Chunk | 1024 B (16 blocks) | 1024 B (8 blocks) |
| Rounds | 7 | 12 |
| G rotations | 16, 12, 8, 7 | 32, 24, 16, 63 (as BLAKE2b) |
| IV | SHA-256 IV | SHA-512 IV (as BLAKE2b) |
| State word 13 | counter, high 32 bits | version (`VERSION = 1`) |
| Default output | 256 bit | 512 bit |

The message permutation, domain flags, tree structure, keyed and key-derivation modes and
extendable output are the same as BLAKE3. A generic reference implementation in
`tests/reference.rs` matches this crate with the USH-512 parameters and the official `blake3` crate
with 32-bit words, 7 rounds and the BLAKE3 constants, in every mode. The full specification is in
[SPEC.md](SPEC.md).

## Comparison

| | **USH-512** | SHA-256 | SHA-512 | SHA3-512 | BLAKE2b-512 | BLAKE3 |
|---|---|---|---|---|---|---|
| Output (bits) | **512** | 256 | 512 | 512 | 512 | 256 (extendable) |
| Collision resistance (bits) | 256 (target) | 128 | 256 | 256 | 256 | 128 |
| Text length (chars) | **86** (base62) / 128 | 64 | 128 | 128 | 128 | 64 |
| Parallel hashing of one input | yes | no | no | no | no | yes |
| Keyed hash built in | yes | HMAC | HMAC | KMAC | yes | yes |
| Standard | – | FIPS 180-4 | FIPS 180-4 | FIPS 202 | RFC 7693 | – |

USH-512 is not the fastest hash: with the same number of threads BLAKE3 is about 3.5 times faster.
It is for when you want a 512-bit output and still want tree-parallel speed. SHA-512, SHA3-512 and
BLAKE2b-512 give 512 bits too, but hash one input on one core.

### Speed (Rust)

One thread unless noted, best of 5 runs. Measured on a shared cloud VM (Linux, Intel Xeon 2.1 GHz
with SHA extensions and AVX-512, 2 vCPUs, Rust 1.97, `--release`); your numbers will differ, but
the ratios are a fair guide. `cargo run --release --example bench` measures your machine.

| Crate | 64 B | 1 KB | 1 MB | 64 MB |
|-------|-----:|-----:|-----:|------:|
| blake3 1.8 `hash()` | 0.07 µs | 1.05 µs | 5.9 GB/s | 4.5 GB/s |
| blake3 1.8 `update_rayon()` (2 threads) | – | – | 9.9 GB/s | 8.7 GB/s |
| **ush512 0.1 `hash()`** (SIMD, 2 threads) | **0.20 µs** | **1.44 µs** | **2.8 GB/s** | **2.6 GB/s** |
| ush512 0.1 `Hasher` (one `update` call, SIMD, 1 thread) | 0.24 µs | 1.48 µs | 1.7 GB/s | 1.3 GB/s |
| sha2 0.11 `Sha256` | 0.11 µs | 0.81 µs | 1.4 GB/s | 1.3 GB/s |
| blake2 0.11 `Blake2b512` | 0.17 µs | 1.26 µs | 0.82 GB/s | 0.78 GB/s |
| sha2 0.11 `Sha512` | 0.26 µs | 2.27 µs | 0.52 GB/s | 0.50 GB/s |
| sha3 0.12 `Sha3_512` | 0.42 µs | 5.94 µs | 0.18 GB/s | 0.18 GB/s |

Many small inputs are faster with `hash_many`, which hashes up to 8 of them at once with AVX-512:
0.09 µs per 64-byte input, 0.68 µs per 1 KB input.

For JavaScript numbers see [ush512-wasm](../ush512-wasm#comparison).

## Command line

```sh
cargo install ush512      # installs the ushsum command
```

```text
ushsum [options] [FILE]...    hash files (no FILE, or -, reads standard input)
ushsum [options] -s TEXT      hash a string

  -b, --base62     base62, 86 characters (default)
      --base16     base16, 128 characters
  -s, --string     hash the next argument as a string (cannot be combined with FILE)
      --backend    print the detected and available SIMD backends
  -h, --help       help
  -V, --version    version
  --               end of options: every later argument is a FILE

Exit status: 0 success, 1 a file could not be read or the output could not be written,
2 usage error (unknown option, missing argument, -s together with FILE)
```

```text
$ ushsum --base16 -s hello
1f3f14be051566b7518384e7e1b92c71097951d628875f949cf571260768aa551a16cfe357da207cdcf7f2de0a9bf085e8a3b34787bb9357bad4085e5c775bb6
$ echo -n hello | ushsum
7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq  -
```

## Library

```sh
cargo add ush512
```

```rust
let h = ush512::hash(b"hello");                     // Hash (64 bytes)
let text = h.to_string();                            // base62, 86 chars (also to_base62 / to_base16)
let back: ush512::Hash = text.parse()?;              // base62 or base16
let many = ush512::hash_many(&[b"a".as_slice(), b"b", b"c"]);

let mut s = ush512::Hasher::new();                   // streaming
s.update(b"hel").update(b"lo");
assert_eq!(s.finalize(), h);

let one = ush512::hash_with_threads(b"hello", 1);    // limit threads (1 = current thread only)
s.update_with_threads(b"more", 4);                   // streaming with up to 4 threads

let mac = ush512::keyed_hash(&[0u8; 64], b"msg");    // keyed hash (MAC), 64-byte key
let key = ush512::derive_key("myapp 2026 session key", b"material");  // DerivedKey, 64 bytes
let long = ush512::derive_key_long("myapp 2026 enc key", b"material", 128);
```

`hash`, `keyed_hash` and `hash_many` split inputs of 64 KiB or more over up to as many threads as
the CPU has, started for each call. On a server that hashes many large inputs at once, use
`hash_with_threads` / `keyed_hash_with_threads` to set the limit. `Hasher::update` hashes whole
subtrees of a large input with SIMD on the current thread (`update_with_threads` also uses other
threads), so a few large calls are much faster than many small ones.

`Hash` implements `Eq` (constant-time with the `subtle` crate, best effort), `Hash`, `Display`
(base62) and `FromStr` (base62 or base16). `DerivedKey` and `DerivedKeyVec` are wiped on drop and never print their contents.

For JavaScript (browsers, Node.js, Cloudflare Workers) use the WebAssembly build,
[`ush512-wasm`](../ush512-wasm) on npm. The algorithm is specified in [SPEC.md](SPEC.md).

## SIMD backends

| Backend | CPUs | Hashes at once | Chosen automatically |
|---------|------|---------------:|----------------------|
| `avx512` | x86_64 (most Intel Xeon, AMD Zen 4 and later) | 8 | first |
| `avx2` | x86_64 (Intel 2013 and later, AMD Zen and later) | 4 | second |
| `neon` | aarch64 (Apple M, AWS Graviton, …) | 2 | yes |
| `portable` | any CPU | 1 | otherwise |
| `sse2`, `simd128` | x86_64, wasm32 | 2 | no (not faster than `portable`) |

Every backend gives the same result. `ushsum --backend` and `ush512::backend::detected()` show the
one in use, and `ush512::backend::hash_with` selects one explicitly.

## Storing hashes in a database

**base62 hashes are case-sensitive** (`a` ≠ `A`). Store them in a column that compares bytes:

| Database | Column |
|----------|--------|
| MySQL / MariaDB | `hash CHAR(86) CHARACTER SET ascii COLLATE ascii_bin NOT NULL` |
| PostgreSQL | `hash CHAR(86) COLLATE "C" NOT NULL` |
| SQL Server | `hash CHAR(86) COLLATE Latin1_General_100_BIN2 NOT NULL` |
| SQLite | `hash TEXT NOT NULL` (keep the default `BINARY`, never `NOCASE`) |

The 64 raw bytes (`BINARY(64)`, `BYTEA`, `BLOB`) are the most compact choice. If you cannot choose
the collation, use base16 (`--base16` / `to_base16`).

## Notes

- **Derived keys of different lengths are prefixes of each other.** Use a different context for
  each purpose (for example `"myapp 2026 enc key"` and `"myapp 2026 mac key"`).
- Wiping covers the values this crate owns. It does not cover CPU registers, temporary copies the
  compiler makes, memory swapped to disk, or keys you pass in yourself.
- Minimum supported Rust version: 1.89 (for the AVX-512 instructions).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
