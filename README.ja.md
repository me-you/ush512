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
|--------------|------|--------|
| [`ush512`](ush512) | Rust ライブラリとコマンド `ushsum`（リファレンス実装） | [crates.io `ush512`](https://crates.io/crates/ush512) |
| [`ush512-wasm`](ush512-wasm) | ブラウザ・Node.js・Cloudflare Workers 向けの WebAssembly 版 | [npm `ush512-wasm`](https://www.npmjs.com/package/ush512-wasm) |

最初に [`ush512/README.ja.md`](ush512/README.ja.md) を読んでください。

## ドキュメント

- [アルゴリズムの仕様書（SPEC.md、英語）](ush512/SPEC.md)
- Rust の API：[docs.rs/ush512](https://docs.rs/ush512)
- JavaScript の API：[ush512-wasm/README.ja.md](ush512-wasm/README.ja.md)
- [変更履歴](ush512/CHANGELOG.md)

## ビルドとテスト

```sh
cd ush512 && cargo test --release && cargo build --release
cd ../ush512-wasm && ./build.sh && node test/node-test.mjs
```

## ライセンス

[Apache License, Version 2.0](LICENSE-APACHE) と [MIT License](LICENSE-MIT) のデュアルライセンスです。どちらかを選んで利用できます。

明示的に別の意思表示をしない限り、Apache-2.0 ライセンスの定義に従ってこのプロジェクトに含めるために意図的に提出された貢献は、追加の条件なしに上記のデュアルライセンスで提供されるものとします。
