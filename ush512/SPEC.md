# USH-512 specification — USH (Unified Scalable Hash)

Version 1 — the algorithm implemented by `ush512` 0.1 (`VERSION = 1`).

This document defines USH-512 precisely enough to write an independent implementation.
The key words MUST, SHOULD and MAY are used as in RFC 2119.

USH-512 follows the structure of BLAKE3 (O'Connor, Aumasson, Neves, Wilcox-O'Hearn, 2020) with
64-bit words. Where this document says "as in BLAKE3", the BLAKE3 specification applies with the
sizes and constants given here.

> USH is an experimental cryptographic hash function that has not yet undergone independent
> cryptanalysis. Its security properties are design targets, not established guarantees. It is not
> recommended for security-critical production use until independently reviewed.

## 1. Notation and parameters

- A *word* is an unsigned 64-bit integer. Addition is modulo 2^64. `>>>` is right rotation of a word.
- Bytes are converted to words in **little-endian** order: bytes `b[8i .. 8i+8]` form word `i`.

| Name | Value |
|------|-------|
| `OUT_LEN` | 64 bytes (default output) |
| `KEY_LEN` | 64 bytes |
| `BLOCK_LEN` | 128 bytes (16 words) |
| `CHUNK_LEN` | 1024 bytes (8 blocks) |
| `ROUNDS` | 12 |
| `VERSION` | 1 |

IV (the SHA-512 initial hash value, as in BLAKE2b):

```text
IV[0] = 0x6a09e667f3bcc908   IV[4] = 0x510e527fade682d1
IV[1] = 0xbb67ae8584caa73b   IV[5] = 0x9b05688c2b3e6c1f
IV[2] = 0x3c6ef372fe94f82b   IV[6] = 0x1f83d9abfb41bd6b
IV[3] = 0xa54ff53a5f1d36f1   IV[7] = 0x5be0cd19137e2179
```

Domain flags (as in BLAKE3):

| Flag | Value |
|------|-------|
| `CHUNK_START` | 1 |
| `CHUNK_END` | 2 |
| `PARENT` | 4 |
| `ROOT` | 8 |
| `KEYED_HASH` | 16 |
| `DERIVE_KEY_CONTEXT` | 32 |
| `DERIVE_KEY_MATERIAL` | 64 |

## 2. Compression function

### 2.1 G function

```text
G(v, a, b, c, d, x, y):
    v[a] = v[a] + v[b] + x
    v[d] = (v[d] ^ v[a]) >>> 32
    v[c] = v[c] + v[d]
    v[b] = (v[b] ^ v[c]) >>> 24
    v[a] = v[a] + v[b] + y
    v[d] = (v[d] ^ v[a]) >>> 16
    v[c] = v[c] + v[d]
    v[b] = (v[b] ^ v[c]) >>> 63
```

### 2.2 Round

```text
round(v, m):
    G(v, 0, 4,  8, 12, m[0],  m[1])
    G(v, 1, 5,  9, 13, m[2],  m[3])
    G(v, 2, 6, 10, 14, m[4],  m[5])
    G(v, 3, 7, 11, 15, m[6],  m[7])
    G(v, 0, 5, 10, 15, m[8],  m[9])
    G(v, 1, 6, 11, 12, m[10], m[11])
    G(v, 2, 7,  8, 13, m[12], m[13])
    G(v, 3, 4,  9, 14, m[14], m[15])
```

### 2.3 Message permutation

The BLAKE3 permutation. After each round except the last, the message words are replaced by
`m'[i] = m[P[i]]` with

```text
P = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]
```

### 2.4 Compression

Inputs: chaining value `h[0..8]`, message block `m[0..16]` (128 bytes as 16 words; a short last
block is padded with zero bytes), `counter` (64-bit), `block_len` (number of input bytes in the
block, 0..=128) and `flags`.

```text
compress(h, m, counter, block_len, flags):
    v = [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7],
         IV[0], IV[1], IV[2], IV[3],
         counter, VERSION, block_len, flags]
    repeat ROUNDS (12) times:
        round(v, m)
        m = permute(m)          # not needed after the last round
    for i in 0..8:
        v[i]     = v[i] ^ v[i + 8]
        v[i + 8] = v[i + 8] ^ h[i]
    return v                    # 16 words
```

Differences from BLAKE3: the counter is a single 64-bit word (state word 12), and state word 13
holds `VERSION` instead of the high half of the counter. A future incompatible change MUST
increase `VERSION`. This separates the versions into different domains, but it does not
guarantee that outputs of different versions never coincide by chance; when stored hashes must
be told apart by version, record the version outside the hash as well.

The *chaining value* of a compression is its first 8 words `v[0..8]`.

## 3. Modes and keys

Every mode has a key `k[0..8]` (8 words) and a mode flag `M`:

| Mode | Key | `M` |
|------|-----|-----|
| hash | `IV` | 0 |
| keyed hash | the 64-byte key, as 8 little-endian words | `KEYED_HASH` |
| derive key — context | `IV` | `DERIVE_KEY_CONTEXT` |
| derive key — material | context key (below) | `DERIVE_KEY_MATERIAL` |

`M` is OR-ed into the flags of every compression in that mode.

**Key derivation** (as in BLAKE3): first hash the UTF-8 bytes of the context string in the
"derive key — context" mode and take the first 64 bytes of its output as the *context key*. Then
hash the key material in the "derive key — material" mode with the context key. The output of the
second step is the derived key. The context string SHOULD be a hard-coded, application-specific
constant.

## 4. Tree hashing

As in BLAKE3, with 1024-byte chunks of eight 128-byte blocks.

### 4.1 Chunks

The input is split into chunks of `CHUNK_LEN` bytes; the last chunk may be shorter. An empty input
is one empty chunk. Chunks are numbered from 0 (the *chunk counter*).

Each chunk is processed block by block, starting with the chaining value `h = k`. For each block:

```text
flags = M
      | CHUNK_START   if this is the first block of the chunk
      | CHUNK_END     if this is the last block of the chunk
h = first 8 words of compress(h, block, chunk_counter, block_len, flags)
```

An empty chunk has one block with `block_len = 0` and both `CHUNK_START` and `CHUNK_END`.

### 4.2 Parents

A parent node combines the chaining values `L` and `R` of its two children:

```text
parent_cv = first 8 words of compress(k, L || R, 0, 128, M | PARENT)
```

(`L || R` is the 16-word block `L[0..8], R[0..8]`; counter 0; block_len 128.)

### 4.3 Tree shape

For `n > 1` chunks, the left subtree holds the largest power of two strictly less than `n` chunks
and the right subtree holds the rest; both are built recursively. With one chunk, the chunk itself
is the root node.

### 4.4 Root and output

The *root node* is the last compression of the tree: the last block of the only chunk, or the
top parent. Its inputs (`h`, `m`, `block_len`, `flags`) are kept and it is compressed again with
`ROOT` added to the flags, once per 128 bytes of output:

```text
for i = 0, 1, 2, ...:
    w = compress(h, m, i, block_len, flags | ROOT)      # counter = output block index
    output bytes [128i .. 128i + 128] = w[0..16] as little-endian bytes
```

The hash value is the first `OUT_LEN = 64` bytes. Longer outputs (XOF) extend it:
the first 64 bytes of any longer output equal the 64-byte hash.

## 5. Text encodings

The 64-byte hash `H` is read as one **big-endian** unsigned integer `x` (`H[0]` is the most
significant byte).

### 5.1 base62 (default)

`x` is written in base 62, most significant digit first, left-padded with `0` to exactly 86
characters (62^85 < 2^512 ≤ 62^86). Alphabet, in ASCII order (value 0 to 61):

```text
0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz
```

base62 strings are case-sensitive, and their string order equals the order of the bytes.
A decoder MUST reject strings that are not 86 characters long, contain other characters, or
encode a value ≥ 2^512.

### 5.2 base16

The 64 bytes in order, two lowercase base16 digits (`0-9a-f`) each (128 characters). Decoders MAY accept
upper case.

## 6. Test vectors

Input: the empty string.

```text
base16  bb4b81ff438d2c809a6b9a51d654740d50019dab1fcffaae7871b386bf0593b67f9780dd7f091ca4f0b6224d33e45c1458dd2b2ccf19f757d3cbf5622b39bc42
base62  hU8UwykzMSakmoAcSfFhuBAzJVNED3Vhos5BbcSmpI6TQIdCxP5ilJaOwr3JSqWaFfbJ1dtRce0I9qobX8buj4
```

Input: `hello` (5 bytes, ASCII).

```text
base16  1f3f14be051566b7518384e7e1b92c71097951d628875f949cf571260768aa551a16cfe357da207cdcf7f2de0a9bf085e8a3b34787bb9357bad4085e5c775bb6
base62  7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq
```

The full set is in [`tests/vectors.txt`](https://github.com/me-you/ush512/blob/main/ush512/tests/vectors.txt) (in the source repository). Each line is

```text
length <TAB> hash <TAB> keyed_hash <TAB> derive_key       (all in base16)
```

where the input is `length` bytes with byte `i` equal to `i mod 251`, the key is the bytes
`0, 1, ..., 63`, and the derive-key context is `"USH-512 2026-11 test vectors"`. The lengths cover
block, chunk and tree boundaries from 0 to 102,400 bytes.

## 7. Relationship to BLAKE3

Replacing the 64-bit parameters with BLAKE3's (32-bit words, rotations 16/12/8/7, 7 rounds,
SHA-256 IV, 64-byte blocks, a 64-bit counter split over words 12 and 13) turns this algorithm
back into BLAKE3. `tests/reference.rs` checks this: a word-size-generic implementation written
from this document matches the `ush512` crate with the parameters above and the official `blake3`
crate with BLAKE3's parameters, in every mode (hash, keyed hash, key derivation, extendable output).

## 8. Security notes

- The design target is 256-bit collision resistance and 512-bit preimage resistance for the
  512-bit output. The 12 rounds are a choice for this wider state (BLAKE2b uses 12, BLAKE3 uses 7);
  no dedicated analysis of reduced-round USH-512 has been published yet.
- Derived keys of different lengths from the same context and material are prefixes of each
  other. Use a separate context per purpose.
