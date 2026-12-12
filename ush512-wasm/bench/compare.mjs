// Speed comparison of ush512-wasm with other hash functions in Node.js (the table in README.md).
//
//   cd .. && ./build.sh            # builds ../pkg
//   cd bench && npm ci && node compare.mjs
//
// Each figure is the best of 5 runs after a warm-up: the time per call for a 64-byte input and the
// throughput for a 16 MB input. The output is a Markdown table, fastest (16 MB) first.
import { createRequire } from "node:module";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import os from "node:os";
import { createBLAKE3, createSHA512 } from "hash-wasm";
import { blake3 as nobleBlake3 } from "@noble/hashes/blake3.js";
import { sha512 as nobleSha512 } from "@noble/hashes/sha2.js";
import { sha3_512 as nobleSha3_512 } from "@noble/hashes/sha3.js";

const require = createRequire(import.meta.url);
const ush = require("../pkg/node/ush512_wasm.js");

const version = (pkg) =>
  JSON.parse(readFileSync(new URL(`node_modules/${pkg}/package.json`, import.meta.url), "utf8")).version;
const minor = (v) => v.split(".").slice(0, 2).join(".");
const hw = minor(version("hash-wasm"));
const noble = minor(version("@noble/hashes"));
const ushVersion = minor(JSON.parse(readFileSync(new URL("../pkg/package.json", import.meta.url), "utf8")).version);

const hashWasmBlake3 = await createBLAKE3();
const hashWasmSha512 = await createSHA512();
const hashWasm = (h) => (d) => {
  h.init();
  h.update(d);
  return h.digest("binary");
};
const native = (alg) => (d) => createHash(alg).update(d).digest();

// [label, output bits, function]
const candidates = [
  ["Node.js `crypto` sha256 (native)", 256, native("sha256")],
  ["Node.js `crypto` sha512 (native)", 512, native("sha512")],
  ["Node.js `crypto` blake2b512 (native)", 512, native("blake2b512")],
  ["Node.js `crypto` sha3-512 (native)", 512, native("sha3-512")],
  [`hash-wasm ${hw} \`blake3\``, 256, hashWasm(hashWasmBlake3)],
  [`hash-wasm ${hw} \`sha512\``, 512, hashWasm(hashWasmSha512)],
  [`@noble/hashes ${noble} \`blake3\``, 256, nobleBlake3],
  [`@noble/hashes ${noble} \`sha512\``, 512, nobleSha512],
  [`@noble/hashes ${noble} \`sha3_512\``, 512, nobleSha3_512],
  [`**ush512-wasm ${ushVersion}** \`hashBytes()\``, 512, ush.hashBytes],
  [`ush512-wasm ${ushVersion} \`hash()\` (base62 text)`, 512, ush.hash],
];

/** Best of 5 runs of `iters` calls; seconds per call */
function best(fn, data, iters) {
  fn(data); // warm-up
  let min = Infinity;
  for (let run = 0; run < 5; run++) {
    const t = process.hrtime.bigint();
    for (let i = 0; i < iters; i++) fn(data);
    min = Math.min(min, Number(process.hrtime.bigint() - t) / 1e9 / iters);
  }
  return min;
}

const small = new Uint8Array(64).map((_, i) => i);
const big = new Uint8Array(16 << 20).map((_, i) => i * 7);

const rows = candidates.map(([label, bits, fn]) => {
  const us = best(fn, small, 20_000) * 1e6;
  const gbps = big.length / best(fn, big, 5) / 1e9;
  return { label, bits, us, gbps };
});
rows.sort((a, b) => b.gbps - a.gbps);

console.log(`Node.js ${process.version}, ${os.cpus()[0].model}, ${os.cpus().length} CPUs, ush512-wasm backend: ${ush.backend()}\n`);
console.log("| Package | Output | 64 B input | 16 MB input |");
console.log("|---------|-------:|-----------:|------------:|");
for (const r of rows) {
  const bold = r.label.startsWith("**");
  const b = (s) => (bold ? `**${s}**` : s);
  console.log(`| ${r.label} | ${b(`${r.bits} bit`)} | ${b(`${r.us.toFixed(2)} µs`)} | ${b(`${r.gbps.toFixed(2)} GB/s`)} |`);
}
