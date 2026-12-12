# USH — Unified Scalable Hash

English | [日本語](README.ja.md)

USH-512 is a fast 512-bit hash function that extends the BLAKE3 design to 64-bit words. SIMD backends
(AVX-512 / AVX2 / NEON) are chosen at run time, and a WebAssembly build runs in JavaScript.

```text
$ ushsum -s hello
7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq    86 characters, base62
```

> ⚠️ USH is an experimental cryptographic hash function that has not yet undergone independent
> cryptanalysis. Its security properties are design targets, not established guarantees. It is not
> recommended for security-critical production use until independently reviewed.

| Directory | Contents | Published as |
|-----------|----------|--------------|
| [`ush512`](ush512) | Rust library and the `ushsum` command (reference implementation) | [crates.io `ush512`](https://crates.io/crates/ush512) |
| [`ush512-wasm`](ush512-wasm) | WebAssembly build for browsers, Node.js and Cloudflare Workers | [npm `ush512-wasm`](https://www.npmjs.com/package/ush512-wasm) |

Start with [`ush512/README.md`](ush512/README.md).

## Documentation

- [Algorithm specification (SPEC.md)](ush512/SPEC.md)
- Rust API: [docs.rs/ush512](https://docs.rs/ush512)
- JavaScript API: [ush512-wasm/README.md](ush512-wasm/README.md)
- [Changelog](ush512/CHANGELOG.md)

## Build and test

```sh
cd ush512 && cargo test --release && cargo build --release
cd ../ush512-wasm && ./build.sh && node test/node-test.mjs
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
