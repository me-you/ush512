# ush512-wasm

[English](README.md) | 日本語

USH（Unified Scalable Hash）の [USH-512](../ush512)（BLAKE3 の構造を 64bit ワードに拡張した 512bit ハッシュ関数）の WebAssembly 版です。
ブラウザ・Web Worker・Node.js・Cloudflare Workers から使えます。
中身はコマンド版（`../ush512`）と同じライブラリで、ハッシュ値も同じです。

```text
hash("hello") → 7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq    86文字・base62
```

> ⚠️ USH は、第三者による独立した暗号解析をまだ受けていない実験的な暗号学的ハッシュ関数です。
> 安全性に関する数値は設計目標であり、保証されたものではありません。独立した評価が完了するまで、
> セキュリティ上重要な本番環境での利用は推奨しません。

## フォルダ構成

```text
ush512-wasm/
├── README.md / README.ja.md
├── Cargo.toml          WASM 版のクレート（本体は ../ush512 を参照）
├── src/lib.rs          JavaScript に公開する関数
├── build.sh            ビルド（pkg/ を作る）
├── scripts/npm-package.mjs  pkg/ を1つの npm パッケージにまとめる（build.sh が呼ぶ）
├── pkg/                npm に公開するパッケージ（package.json）
│   ├── web/            ブラウザ用（"ush512-wasm/web"、init() が必要）
│   ├── node/           Node.js 用（"ush512-wasm" を Node.js で読んだとき）
│   └── bundler/        Vite・webpack など用（"ush512-wasm" をバンドラーで読んだとき）
├── test/
│   └── node-test.mjs   Node.js での動作確認（../ush512/tests のテストベクタとも照合）
└── example/
    ├── index.html      ブラウザで試せるデモ（文字列・ファイル）
    └── cloudflare/     Cloudflare Workers の例（worker.js・wrangler.toml）
```

`pkg/` は `./build.sh` で作ります（Git には入れません）。`cd pkg && npm publish` で npm に公開します。

## インストール

```sh
npm install ush512-wasm
```

## 使い方

### Node.js・Vite・webpack などのバンドラー

```js
import { hash } from "ush512-wasm";      // または const { hash } = require("ush512-wasm");

hash("hello");   // "7FnNZIQZ0Iacnn…"
```

初期化は不要です。Node.js は 18 以上。

### バンドラーを使わないブラウザ・Web Worker

`web` 版を使い、最初に一度 `init()` を呼びます。

```html
<script type="module">
  import init, { hash } from "https://cdn.jsdelivr.net/npm/ush512-wasm/web/ush512_wasm.js";
  await init();
  console.log(hash("hello"));
</script>
```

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

大きなリクエストを少しずつ読みながらハッシュする例は [`example/cloudflare`](example/cloudflare) にあります。

## API

入力（`HashInput`）は文字列（UTF-8 としてハッシュ）・`Uint8Array`・`ArrayBuffer` のどれかです。
文字列の出力は既定で base62（`0-9A-Za-z`・86 文字）、`{ base16: true }` で base16（`0-9a-f`・128 文字）です。

```js
hash(input);                         // base62・86 文字
hash(input, { base16: true });       // base16・128 文字
hashBytes(input);                    // Uint8Array(64)
hashMany([a, b, c]);                 // string[]（それぞれ hash() と同じ値。配列のみ・1回 10 万件／64MiB まで）

keyedHash(key, input);               // 鍵付きハッシュ（MAC）。key は 64 バイトの Uint8Array
deriveKey("myapp 2026 session key", material);        // 鍵導出 → Uint8Array(64)
deriveKey("myapp 2026 enc key", material, 32);        // 長さの指定（1〜4096 の整数）

const h = new Hasher();              // ストリーミング。鍵付きは Hasher.keyed(key)
h.update("hel");
h.update(bytes);
h.finalize();                        // finalize({ base16: true })・finalizeBytes() も可
h.free();                            // 任意: GC を待たずに解放（鍵付きならこの時点で消去）

convert(text);                       // base62 に変換（入力が base62 か base16 かは長さで判定）
convert(text, { base16: true });     // base16 に変換
isValid(text);                       // true / false
toBytes(text);                       // Uint8Array(64)
backend();                           // "portable"
```

不正な入力・鍵・長さ・オプションは `Error` を投げます（`isValid` は投げません）。TypeScript の型定義も入っています。

## 他のパッケージとの比較

Node.js 22 での時間です（5回測った最速値、既定のビルド＝`portable` 実装）。手元では [`bench/compare.mjs`](bench/compare.mjs) で同じ表を作れます（`./build.sh` のあと `cd bench && npm ci && node compare.mjs`）。
共有のクラウド環境（Linux・Intel Xeon 2.1GHz・2 vCPU）での計測なので、
実機では値が変わりますが、比率の目安になります。

| パッケージ | 出力 | 64B の入力 | 16MB の入力 |
|------------|-----:|-----------:|------------:|
| Node.js `crypto` sha256（ネイティブ） | 256bit | 1.32µs | 1.31GB/s |
| Node.js `crypto` blake2b512（ネイティブ） | 512bit | 1.52µs | 0.77GB/s |
| Node.js `crypto` sha512（ネイティブ） | 512bit | 1.47µs | 0.59GB/s |
| hash-wasm 4.13 `blake3` | 256bit | 0.56µs | 0.59GB/s |
| @noble/hashes 2.5 `blake3` | 256bit | 0.25µs | 0.41GB/s |
| **ush512-wasm 0.1** `hashBytes()` | **512bit** | **0.70µs** | **0.39GB/s** |
| ush512-wasm 0.1 `hash()`（base62 の文字列） | 512bit | 1.39µs | 0.38GB/s |
| hash-wasm 4.13 `sha512` | 512bit | 0.69µs | 0.35GB/s |
| Node.js `crypto` sha3-512（ネイティブ） | 512bit | 1.67µs | 0.19GB/s |
| @noble/hashes 2.5 `sha512` | 512bit | 1.85µs | 0.09GB/s |
| @noble/hashes 2.5 `sha3_512` | 512bit | 1.27µs | 0.08GB/s |

`hash()`（base62 の文字列）は、文字列への変換の分だけ `hashBytes()` より1回あたり約 0.7µs 長くかかります。
JavaScript では USH-512 は1スレッド・SIMD なしで動くので、Node.js のネイティブの SHA-2 より速くはなりません。
JavaScript で USH-512 を計算するための手段として使ってください。サーバーではネイティブ版 [`ush512`](https://crates.io/crates/ush512) が1スレッドで約4倍、2スレッドで約7倍速いです。

## 注意

- **長さだけ変えた鍵導出は、短い方が長い方の先頭と同じになります。** 用途ごとにコンテキストを変えてください（例: `"myapp 2026 enc key"` と `"myapp 2026 mac key"`）。
- WASM のメモリにコピーした鍵と鍵の材料は使用後に消去し、鍵付きの `Hasher` は解放時に消去します。
  `deriveKey` は鍵を返すための追加のコピーを WASM のメモリに作りません。Rust が管理する鍵のバッファから返す `Uint8Array` へコピーし、そのバッファは使用後に消去します。
  JavaScript 側のコピー（渡した鍵の配列、受け取った導出鍵）は利用者の管理です。使い終わったら `fill(0)` で上書きしてください。
- `Hasher.update(text)` は文字列を1回ごとに UTF-8 に変換します。長い文字列を分けて渡すときは、先にバイト列にしてから（`new TextEncoder().encode(text)`）`Uint8Array` を分割してください。
  文字列を `slice()` で分けると、絵文字などのサロゲートペアが途中で切れ、それぞれ U+FFFD（置換文字）になります。
- base62 は**大文字・小文字を区別**します。保存先では `ascii_bin` などのバイナリ照合順序を使うか、64バイトのまま保存してください
  （[本体の README](../ush512/README.ja.md) を参照）。
- アルゴリズムの仕様: [SPEC.md](../ush512/SPEC.md)（英語）

## ソースからのビルド

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
./build.sh                         # pkg/ = npm パッケージ（web・node・bundler の 3 種類）
node test/node-test.mjs            # ../ush512/tests のテストベクタとも照合する
cd pkg && npm publish
```

デモは `python3 -m http.server` を実行して `http://localhost:8000/example/` を開きます。

## ライセンス

Apache License 2.0（[LICENSE-APACHE](LICENSE-APACHE)）と MIT License（[LICENSE-MIT](LICENSE-MIT)）のデュアルライセンスです。使う人がどちらか好きな方を選べます。
