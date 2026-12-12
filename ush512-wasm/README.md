# ush512-wasm

English | [日本語](README.ja.md)

The WebAssembly build of [USH-512](../ush512) of USH (Unified Scalable Hash), a 512-bit hash function that extends the BLAKE3
structure to 64-bit words, for browsers, Web Workers, Node.js and Cloudflare Workers. It shares its
Rust code with the [`ush512`](https://crates.io/crates/ush512) crate, so hash values are identical.

```text
hash("hello") → 7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq    86 characters, base62
```

> ⚠️ USH is an experimental cryptographic hash function that has not yet undergone independent
> cryptanalysis. Its security properties are design targets, not established guarantees. It is not
> recommended for security-critical production use until independently reviewed.

## Install

```sh
npm install ush512-wasm
```

## Usage

### Node.js, Vite, webpack and other bundlers

```js
import { hash } from "ush512-wasm";      // or: const { hash } = require("ush512-wasm");

hash("hello");   // "7FnNZIQZ0Iacnn…"
```

No initialization is needed. Node.js 18 or later.

### Browsers without a bundler, Web Workers

Use the `web` build and call `init()` once:

```html
<script type="module">
  import init, { hash } from "https://cdn.jsdelivr.net/npm/ush512-wasm/web/ush512_wasm.js";
  await init();
  console.log(hash("hello"));
</script>
```

With a bundler or import map you can write `import init, { hash } from "ush512-wasm/web"`.

### Cloudflare Workers

```js
import { initSync, hash } from "ush512-wasm/web";
import wasmModule from "ush512-wasm/web/ush512_wasm_bg.wasm";

initSync({ module: wasmModule });

export default {
  async fetch(request) {
    return new Response(hash(await request.arrayBuffer()));
  },
};
```

See [`example/cloudflare`](example/cloudflare), which also streams large request bodies.

## API

Inputs (`HashInput`) are a string (hashed as UTF-8), a `Uint8Array` or an `ArrayBuffer`.
Text output is base62 (`0-9A-Za-z`, 86 characters) by default, or base16 (`0-9a-f`,
128 characters) with `{ base16: true }`.

```js
hash(input);                         // base62, 86 characters
hash(input, { base16: true });       // base16, 128 characters
hashBytes(input);                    // Uint8Array(64)
hashMany([a, b, c]);                 // string[], each equal to hash() (an array; up to 100,000 inputs / 64 MiB per call)

keyedHash(key, input);               // keyed hash (MAC); key is a 64-byte Uint8Array
deriveKey("myapp 2026 session key", material);        // Uint8Array(64)
deriveKey("myapp 2026 enc key", material, 32);        // other lengths: an integer from 1 to 4096

const h = new Hasher();              // streaming; or Hasher.keyed(key)
h.update("hel");
h.update(bytes);
h.finalize();                        // also finalize({ base16: true }) and finalizeBytes()
h.free();                            // optional: frees (and, if keyed, wipes) it now instead of at GC

convert(text);                       // to base62 (input form detected by length)
convert(text, { base16: true });     // to base16
isValid(text);                       // true / false
toBytes(text);                       // Uint8Array(64)
backend();                           // "portable"
```

Invalid inputs, keys, lengths or options throw an `Error` (`isValid` never throws).
TypeScript definitions are included.

## Comparison

Time in Node.js 22 (best of 5 runs), on a shared cloud VM (Linux, Intel Xeon 2.1 GHz, 2 vCPUs),
with the default build (`portable` backend). Your numbers will differ, but the ratios are a fair
guide. [`bench/compare.mjs`](bench/compare.mjs) produces this table on your machine
(`./build.sh`, then `cd bench && npm ci && node compare.mjs`).

| Package | Output | 64 B input | 16 MB input |
|---------|-------:|-----------:|------------:|
| Node.js `crypto` sha256 (native) | 256 bit | 1.32 µs | 1.31 GB/s |
| Node.js `crypto` blake2b512 (native) | 512 bit | 1.52 µs | 0.77 GB/s |
| Node.js `crypto` sha512 (native) | 512 bit | 1.47 µs | 0.59 GB/s |
| hash-wasm 4.13 `blake3` | 256 bit | 0.56 µs | 0.59 GB/s |
| @noble/hashes 2.5 `blake3` | 256 bit | 0.25 µs | 0.41 GB/s |
| **ush512-wasm 0.1** `hashBytes()` | **512 bit** | **0.70 µs** | **0.39 GB/s** |
| ush512-wasm 0.1 `hash()` (base62 text) | 512 bit | 1.39 µs | 0.38 GB/s |
| hash-wasm 4.13 `sha512` | 512 bit | 0.69 µs | 0.35 GB/s |
| Node.js `crypto` sha3-512 (native) | 512 bit | 1.67 µs | 0.19 GB/s |
| @noble/hashes 2.5 `sha512` | 512 bit | 1.85 µs | 0.09 GB/s |
| @noble/hashes 2.5 `sha3_512` | 512 bit | 1.27 µs | 0.08 GB/s |

`hash()` (base62 text) takes about 0.7 µs more per call than `hashBytes()` for the text encoding.
In JavaScript USH-512 runs on one thread without SIMD, so it is not faster than the native SHA-2 in
Node.js. It is the only way to compute USH-512 hashes in JavaScript; on servers, the native
[`ush512`](https://crates.io/crates/ush512) crate is about four times faster on one thread, and
about seven times with two.

## Notes

- **Derived keys of different lengths are prefixes of each other.** Use a different context for
  each purpose (for example `"myapp 2026 enc key"` and `"myapp 2026 mac key"`).
- Keys and key material copied into WASM memory are wiped after use, and a keyed `Hasher` is wiped
  when freed. `deriveKey` makes no extra copy in WASM memory to return the key: it copies the result
  from the Rust key buffer, which is wiped after use, into the returned `Uint8Array`. Copies on the JavaScript side (your key arrays, derived keys you receive) are up to you:
  overwrite them with `fill(0)` when done.
- `Hasher.update(text)` converts each string to UTF-8 on its own. To feed one long string in
  pieces, encode it first (`new TextEncoder().encode(text)`) and split the `Uint8Array`: splitting the
  string with `slice()` can cut an emoji (a surrogate pair) in half, and each half then becomes U+FFFD.
- base62 output is **case-sensitive**. Store it with a binary collation, or store the 64 bytes
  (see the [main README](../ush512#storing-hashes-in-a-database)).
- Algorithm specification: [SPEC.md](../ush512/SPEC.md).

## Building from source

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
./build.sh                         # pkg/ = the npm package (web, node, bundler builds)
node test/node-test.mjs            # also checks the Rust test vectors in ../ush512/tests
cd pkg && npm publish
```

Try the demo with `python3 -m http.server` and open `http://localhost:8000/example/`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
