// Tests for ush512-wasm (Node.js 18+)
//   ./build.sh && node test/node-test.mjs
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { dirname } from "node:path";
import assert from "node:assert/strict";

const require = createRequire(import.meta.url);
const ush = require("../pkg/node/ush512_wasm.js");
const { hash, hashBytes, hashMany, keyedHash, deriveKey, Hasher, convert, isValid, toBytes, backend } = ush;

let passed = 0;
function test(name, fn) {
  try {
    fn();
    passed++;
    console.log(`ok   ${name}`);
  } catch (e) {
    console.error(`FAIL ${name}\n     ${e.message}`);
    process.exitCode = 1;
  }
}

const B62 = "7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq";
const B16 =
  "1f3f14be051566b7518384e7e1b92c71097951d628875f949cf571260768aa551a16cfe357da207cdcf7f2de0a9bf085e8a3b34787bb9357bad4085e5c775bb6";
const toBase16 = (b) => Buffer.from(b).toString("hex");
const enc = new TextEncoder();

test("hash of 'hello' (base62 default, base16 option)", () => {
  assert.equal(hash("hello"), B62);
  assert.equal(hash("hello", { base16: true }), B16);
  assert.equal(hash("hello", { base16: false }), B62);
  assert.equal(hash("hello", {}), B62);
  assert.equal(hash("hello", null), B62);
});

test("strings are UTF-8; Uint8Array and ArrayBuffer give the same result", () => {
  const s = "日本語 ✓ 🎉";
  const b = enc.encode(s);
  assert.equal(hash(s), hash(b));
  assert.equal(hash(b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength)), hash(s));
  // a view into a larger buffer only hashes its own bytes
  const big = new Uint8Array(100).fill(7);
  big.set(b, 10);
  assert.equal(hash(big.subarray(10, 10 + b.length)), hash(s));
});

test("matches the Rust test vectors (hash, keyed hash, key derivation)", () => {
  const lines = readFileSync(new URL("../../ush512/tests/vectors.txt", import.meta.url), "utf8").trim().split("\n");
  const key = Uint8Array.from({ length: 64 }, (_, i) => i);
  for (const line of lines) {
    const [n, h, k, d] = line.split("\t");
    const data = Uint8Array.from({ length: Number(n) }, (_, i) => i % 251);
    assert.equal(hash(data, { base16: true }), h, `hash ${n}`);
    assert.equal(keyedHash(key, data, { base16: true }), k, `keyed ${n}`);
    assert.equal(toBase16(deriveKey("USH-512 2026-11 test vectors", data)), d, `derive ${n}`);
  }
  assert.equal(lines.length, 35);
});

test("hashBytes / toBytes", () => {
  const b = hashBytes("hello");
  assert.ok(b instanceof Uint8Array);
  assert.equal(b.length, 64);
  assert.equal(toBase16(b), B16);
  assert.deepEqual(toBytes(B62), b);
  assert.deepEqual(toBytes(B16.toUpperCase()), b);
});

test("hashMany equals hash one by one", () => {
  const inputs = Array.from({ length: 1000 }, (_, i) => (i % 3 ? `node-${i}`.repeat(i % 50) : enc.encode(`n${i}`.repeat(i))));
  const many = hashMany(inputs);
  assert.equal(many.length, inputs.length);
  inputs.forEach((x, i) => assert.equal(many[i], hash(x), `#${i}`));
  assert.deepEqual(hashMany(["a", "b"], { base16: true }), [hash("a", { base16: true }), hash("b", { base16: true })]);
  assert.deepEqual(hashMany([]), []);
});

test("Hasher: streaming in pieces equals one-shot", () => {
  const data = Uint8Array.from({ length: 70_000 }, (_, i) => (i * 7) % 256);
  const h = new Hasher();
  for (let i = 0; i < data.length; i += 997) h.update(data.subarray(i, i + 997));
  assert.equal(h.finalize(), hash(data));
  assert.equal(h.finalize({ base16: true }), hash(data, { base16: true }));
  assert.deepEqual(h.finalizeBytes(), hashBytes(data));
  const s = new Hasher();
  s.update("hel");
  s.update(enc.encode("lo"));
  assert.equal(s.finalize(), B62);
  s.free();
});

test("keyed: Hasher.keyed equals keyedHash, and differs from plain", () => {
  const key = new Uint8Array(64).fill(9);
  const k = Hasher.keyed(key);
  k.update("msg");
  assert.equal(k.finalize(), keyedHash(key, "msg"));
  assert.notEqual(keyedHash(key, "msg"), hash("msg"));
  k.free();
});

test("deriveKey: lengths, prefixes and contexts", () => {
  const k64 = deriveKey("app ctx", "material");
  assert.equal(k64.length, 64);
  const k128 = deriveKey("app ctx", "material", 128);
  assert.equal(k128.length, 128);
  assert.deepEqual(k128.subarray(0, 64), k64); // shorter key is a prefix
  assert.equal(deriveKey("app ctx", "material", 4096).length, 4096);
  assert.notDeepEqual(deriveKey("other ctx", "material"), k64);
});

test("convert and isValid", () => {
  assert.equal(convert(B62, { base16: true }), B16);
  assert.equal(convert(B16), B62);
  assert.equal(convert(B16.toUpperCase()), B62);
  assert.equal(convert(B62), B62);
  assert.ok(isValid(B62) && isValid(B16));
  for (const s of ["", "abc", B62.slice(1), B16.slice(1), "z".repeat(86), "g".repeat(128)]) {
    assert.equal(isValid(s), false, s);
    assert.throws(() => convert(s), /86 base62 or 128 base16/, s);
  }
});

test("invalid arguments throw", () => {
  assert.throws(() => hash(123), /string, Uint8Array or ArrayBuffer/);
  assert.throws(() => hash({}), /string, Uint8Array or ArrayBuffer/);
  assert.throws(() => hashMany(["ok", 5]), /inputs\[1\]/);
  assert.throws(() => keyedHash(new Uint8Array(32), "x"), /key must be 64 bytes: 32/);
  assert.throws(() => Hasher.keyed(new Uint8Array(65)), /key must be 64 bytes/);
  assert.throws(() => deriveKey("c", "m", 0), /length must be an integer from 1 to 4096/);
  assert.throws(() => deriveKey("c", "m", 4097), /length must be an integer from 1 to 4096/);
  assert.throws(() => hash("x", 5), /object/);
  assert.throws(() => hash("x", { base16: "yes" }), /base16 must be true or false/);
  assert.throws(() => new Hasher().update(1), /string, Uint8Array or ArrayBuffer/);
});

test("deriveKey: length is checked before any conversion", () => {
  // JavaScript's `>>> 0` would turn each of these into 1
  for (const len of [1.5, 2 ** 32 + 1, -(2 ** 32) + 1, -1, NaN, Infinity, "64", {}, true]) {
    assert.throws(() => deriveKey("c", "m", len), /length must be an integer from 1 to 4096/, String(len));
  }
  assert.equal(deriveKey("c", "m", undefined).length, 64);
  assert.equal(deriveKey("c", "m", null).length, 64);
  assert.equal(deriveKey("c", "m", 1).length, 1);
  assert.equal(deriveKey("c", "m", 4096.0).length, 4096);
});

test("hashMany: only arrays, with limits", () => {
  // Array.from() would hash a string character by character, and a number or object as []
  for (const v of ["abc", 123, {}, { length: 2 }, new Uint8Array(3), null, undefined]) {
    assert.throws(() => hashMany(v), /inputs must be an array/, String(v));
  }
  assert.deepEqual(hashMany([]), []);
  assert.throws(() => hashMany(new Array(100_001).fill("")), /too many inputs: 100001/);
  assert.equal(hashMany(new Array(100_000).fill("")).length, 100_000);
  const mib = new Uint8Array(1 << 20);
  assert.throws(() => hashMany(new Array(65).fill(mib)), /too large in total/);
  assert.equal(hashMany(new Array(64).fill(mib)).length, 64);
});

/// A fresh instance of the module whose glue code also exposes the WASM memory (`__memory`),
/// or null if the generated glue code no longer has the expected shape
function loadWithMemory() {
  const glue = require.resolve("../pkg/node/ush512_wasm.js");
  const marker = "let wasm = wasmInstance.exports;";
  const src = readFileSync(glue, "utf8");
  if (!src.includes(marker)) {
    console.log("     (skipped: the generated glue code changed; update the marker in loadWithMemory)");
    return null;
  }
  const Module = require("node:module");
  const m = new Module(glue);
  m.filename = glue;
  m.paths = Module._nodeModulePaths(dirname(glue));
  m._compile(src.replace(marker, `${marker} exports.__memory = wasm.memory;`), glue);
  return m.exports;
}

test("deriveKey leaves no copy of the key in WASM memory", () => {
  const m = loadWithMemory();
  if (!m) return;
  const material = new Uint8Array(4096).map((_, i) => (i * 7 + 3) & 0xff);
  const key = m.deriveKey("residue test", material, 4096);
  const mem = new Uint8Array(m.__memory.buffer);
  const all = Buffer.from(mem.buffer);
  for (let start = 0; start < key.length; start += 16) {
    const needle = Buffer.from(key.subarray(start, start + 16));
    assert.equal(all.indexOf(needle), -1, `key bytes ${start}..${start + 16} found in WASM memory`);
  }
});

test("hashMany refuses an oversized batch before copying it", () => {
  const m = loadWithMemory();
  if (!m) return;
  const before = m.__memory.buffer.byteLength;
  const big = new Uint8Array(200 << 20); // 200 MiB, far over the 64 MiB limit
  assert.throws(() => m.hashMany([big]), /too large in total/);
  assert.throws(() => m.hashMany([big.buffer]), /too large in total/);
  assert.throws(() => m.hashMany(["x", new Uint8Array(64 << 20)]), /too large in total/);
  // A string whose UTF-8 form is too large: 30 M euro signs = 90 MB (but only 30 M code units)
  assert.throws(() => m.hashMany(["€".repeat(30_000_000)]), /too large in total/);
  assert.ok(m.__memory.buffer.byteLength - before < 16 << 20, "WASM memory grew while refusing");

  // Exactly at the limit is accepted, one byte more is not (2-byte characters, counted exactly)
  const max = 64 << 20;
  assert.equal(m.hashMany(["é".repeat(max / 2)]).length, 1);
  assert.throws(() => m.hashMany(["é".repeat(max / 2), "a"]), /too large in total/);
  // A surrogate pair is 4 bytes, also when it straddles the 64 Ki-unit slices used for counting
  const s = "a" + "😀".repeat((max - 4) / 4) + "abc";
  assert.equal(enc.encode(s).length, max);
  assert.deepEqual(m.hashMany([s]), [m.hash(s)]);
  assert.throws(() => m.hashMany([s + "!"]), /too large in total/);
  // A lone high surrogate (3 bytes as U+FFFD) right before a slice boundary, followed by a real
  // pair that must not be cut: exactly at the limit is still accepted
  const lone = "a".repeat(65_535) + "\uD800😀";
  const rest = max - enc.encode(lone).length;
  assert.equal(enc.encode(lone).length, 65_535 + 3 + 4);
  assert.equal(m.hashMany([lone, new Uint8Array(rest)]).length, 2);
  assert.throws(() => m.hashMany([lone, new Uint8Array(rest + 1)]), /too large in total/);
  const loneBig = lone + "a".repeat(rest);
  assert.equal(enc.encode(loneBig).length, max);
  assert.deepEqual(m.hashMany([loneBig]), [m.hash(loneBig)]);
});

test("Hasher.update: split a long string as bytes, not with slice()", () => {
  const text = "party 🎉 time";
  const bytes = enc.encode(text);
  const h = new Hasher();
  h.update(bytes.subarray(0, 8));
  h.update(bytes.subarray(8));
  assert.equal(h.finalize(), hash(text));
});

test("backend", () => {
  assert.ok(["portable", "simd128"].includes(backend()), backend());
});

// Rough speed
function bench(label, fn, n, unit) {
  fn(); // warm-up
  const t = process.hrtime.bigint();
  fn();
  const ns = Number(process.hrtime.bigint() - t);
  console.log(`     ${label}: ${unit(ns, n)}`);
}
console.log(`\nSpeed (backend: ${backend()}):`);
const perItem = (ns, n) => `${(ns / n / 1000).toFixed(2)} µs/input`;
const perByte = (ns, n) => `${(n / ns).toFixed(2)} GB/s`;
const small = Array.from({ length: 10_000 }, (_, i) => `node-${i}-`.padEnd(64, "x"));
bench("hash(64 B string) one by one", () => small.forEach((s) => hash(s)), small.length, perItem);
bench("hashMany(10,000 × 64 B)", () => hashMany(small), small.length, perItem);
const big = new Uint8Array(16 << 20).fill(0x5a);
bench("hash(16 MB Uint8Array)", () => hash(big), big.length, perByte);

console.log(`\n${passed} passed`);
