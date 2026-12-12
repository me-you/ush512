# USH（Unified Scalable Hash）

[English](README.md) | 日本語

USH-512 は、BLAKE3 の構造を 64bit ワードに拡張した、高速な 512bit ハッシュ関数です。CPU に合わせて SIMD 実装
（AVX-512 / AVX2 / NEON）を自動で選びます。JavaScript からは WebAssembly 版を使えます。

```text
$ ushsum -s hello
7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq    86文字・base62
```

> ⚠️ USH は、第三者による独立した暗号解析をまだ受けていない実験的な暗号学的ハッシュ関数です。
> 安全性に関する数値は設計目標であり、保証されたものではありません。独立した評価が完了するまで、
> セキュリティ上重要な本番環境での利用は推奨しません。

| ディレクトリ | 内容 | 公開先 |
|---|---|---|
| `ush512` | Rust 版（本体・リファレンス実装）とコマンド `ushsum` | crates.io `ush512` |
| `ush512-wasm` | WASM 版（ブラウザ・Node.js・Cloudflare Workers） | npm `ush512-wasm` |

使い方は各ディレクトリの README.ja.md を見てください。最初に読むなら `ush512/README.ja.md` です。

## ビルドの順番

```sh
cd ush512 && cargo test --release && cargo build --release
cd ../ush512-wasm && ./build.sh && node test/node-test.mjs
```

## ドキュメント

- アルゴリズムの仕様書:`ush512/SPEC.md`（英語）
- Rust の API:[docs.rs/ush512](https://docs.rs/ush512)
- JavaScript の API:`ush512-wasm/README.md`
- 変更履歴:`ush512/CHANGELOG.md`

## ライセンス

Apache License 2.0（[LICENSE-APACHE](LICENSE-APACHE)）と MIT License（[LICENSE-MIT](LICENSE-MIT)）のデュアルライセンスです。使う人がどちらか好きな方を選べます。
