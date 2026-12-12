# USH（Unified Scalable Hash）

[English](README.md) | 日本語

高速な 512bit ハッシュ関数 USH-512 の Rust ライブラリとコマンド（`ushsum`）です。

```text
$ ushsum -s hello
7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq    ← 86文字（既定）
```

USH-512 は BLAKE3 の設計をもとに、ワードを 64bit、内部状態を 1024bit、出力を 512bit に広げたものです。

- **512bit の出力**：衝突耐性 256bit を目標にしています（SHA-256・BLAKE3 は 128bit）。
- **速い**：CPU に合わせて AVX-512・AVX2・NEON を自動で選び、大きな入力は複数スレッドで計算します。
  大きな入力では SHA-512・SHA3-512・BLAKE2b-512 より速くなります（下の比較を参照）。
- **短い文字列**：base62（`0-9A-Za-z`・86文字。ASCII 順なので、文字列の順序がバイト列の順序と一致）、
  または base16（`0-9a-f`・128文字）で表せます。
- **複数のモード**：通常のハッシュ・鍵付きハッシュ（MAC）・鍵導出・任意長出力・ストリーミングを1つの関数で使えます。
- **鍵の消去**：鍵と、鍵から作った内部状態は、破棄するときにゼロで上書きされます。

> ⚠️ USH は、第三者による独立した暗号解析をまだ受けていない実験的な暗号学的ハッシュ関数です。
> 安全性に関する数値は設計目標であり、保証されたものではありません。独立した評価が完了するまで、
> セキュリティ上重要な本番環境での利用は推奨しません。
> 標準規格のハッシュ関数が求められる場面では、SHA-2・SHA-3・BLAKE3 を使ってください。

## 設計

| | BLAKE3 | USH-512 |
|---|---|---|
| ワード | 32bit | 64bit |
| 内部状態 | 512bit | 1024bit |
| チェイン値・鍵 | 256bit | 512bit |
| ブロック | 64B | 128B |
| チャンク | 1024B（16ブロック） | 1024B（8ブロック） |
| ラウンド数 | 7 | 12 |
| G 関数の回転量 | 16, 12, 8, 7 | 32, 24, 16, 63（BLAKE2b と同じ） |
| IV | SHA-256 の IV | SHA-512 の IV（BLAKE2b と同じ） |
| 状態ワード 13 | カウンタの上位 32bit | バージョン（`VERSION = 1`） |
| 既定の出力 | 256bit | 512bit |

メッセージの並べ替え・ドメインフラグ・ツリー構造・鍵付き／鍵導出モード・任意長出力は BLAKE3 と同じです。
`tests/reference.rs` の汎用参照実装は、USH-512 のパラメータでこの crate と、32bit ワード・7 ラウンド・BLAKE3 の定数で公式の `blake3` crate と、全モードで一致することを確認しています。
完全な仕様は [SPEC.md](SPEC.md)（英語）にあります。

## 比較

| | **USH-512** | SHA-256 | SHA-512 | SHA3-512 | BLAKE2b-512 | BLAKE3 |
|---|---|---|---|---|---|---|
| 出力（bit） | **512** | 256 | 512 | 512 | 512 | 256（延長可） |
| 衝突耐性（bit） | 256（目標） | 128 | 256 | 256 | 256 | 128 |
| 文字数 | **86**（base62）／128 | 64 | 128 | 128 | 128 | 64 |
| 1つの入力を並列に計算 | ○ | × | × | × | × | ○ |
| 鍵付きハッシュ | 内蔵 | HMAC | HMAC | KMAC | 内蔵 | 内蔵 |
| 標準規格 | – | FIPS 180-4 | FIPS 180-4 | FIPS 202 | RFC 7693 | – |

USH-512 はいちばん速いハッシュではありません。同じスレッド数なら BLAKE3 のほうが約3.5倍速いです。
512bit の出力がほしく、かつツリー構造による並列計算の速さもほしい場合のための関数です。
SHA-512・SHA3-512・BLAKE2b-512 も 512bit を出力しますが、1つの入力は1コアでしか計算できません。

### 速度（Rust）

特に書いていないものは1スレッド、5回測った最速値です。共有のクラウド環境（Linux・Intel Xeon 2.1GHz（SHA 拡張命令・AVX-512 あり）・2 vCPU・Rust 1.97・`--release`）での計測なので、
実機では値が変わりますが、比率の目安になります。`cargo run --release --example bench` で手元の値を測れます。

| crate | 64B | 1KB | 1MB | 64MB |
|-------|-----:|-----:|-----:|------:|
| blake3 1.8 `hash()` | 0.07µs | 1.05µs | 5.9GB/s | 4.5GB/s |
| blake3 1.8 `update_rayon()`（2スレッド） | – | – | 9.9GB/s | 8.7GB/s |
| **ush512 0.1 `hash()`**（SIMD・2スレッド） | **0.20µs** | **1.44µs** | **2.8GB/s** | **2.6GB/s** |
| ush512 0.1 `Hasher`（`update` 1回・SIMD・1スレッド） | 0.24µs | 1.48µs | 1.7GB/s | 1.3GB/s |
| sha2 0.11 `Sha256` | 0.11µs | 0.81µs | 1.4GB/s | 1.3GB/s |
| blake2 0.11 `Blake2b512` | 0.17µs | 1.26µs | 0.82GB/s | 0.78GB/s |
| sha2 0.11 `Sha512` | 0.26µs | 2.27µs | 0.52GB/s | 0.50GB/s |
| sha3 0.12 `Sha3_512` | 0.42µs | 5.94µs | 0.18GB/s | 0.18GB/s |

小さい入力がたくさんある場合は `hash_many` を使うと、AVX-512 で最大8件を同時に計算するので速くなります
（64B の入力1件あたり 0.09µs、1KB で 0.68µs）。

JavaScript での数値は [ush512-wasm](../ush512-wasm/README.ja.md#比較) を見てください。

## コマンド

```sh
cargo install ush512      # コマンド ushsum をインストール
```

```text
ushsum [オプション] [ファイル]...   ファイルのハッシュを表示（省略または - で標準入力）
ushsum [オプション] -s 文字列       文字列のハッシュを表示

  -b, --base62     base62・86文字（既定）
      --base16     base16・128文字
  -s, --string     続く引数を文字列としてハッシュする（ファイルとは併用不可）
      --backend    使える SIMD 実装と、使用中の実装を表示
  -h, --help       使い方
  -V, --version    バージョン
  --               オプションの終わり（以降の引数はすべてファイル名）

終了コード：0 成功、1 ファイルを読めない・出力に書けない、
2 使い方の誤り（未知のオプション・引数不足・-s とファイルの併用）
```

```text
$ ushsum --base16 -s hello
1f3f14be051566b7518384e7e1b92c71097951d628875f949cf571260768aa551a16cfe357da207cdcf7f2de0a9bf085e8a3b34787bb9357bad4085e5c775bb6
$ echo -n hello | ushsum
7FnNZIQZ0IacnnEweKZR3255Sguym1xUYkavSSDlmQEWaxVLOXBxRjgbSvNR6UMJgT3MBTDe6YpTxOtpE1AVzq  -
```

## ライブラリ

```sh
cargo add ush512
```

```rust
let h = ush512::hash(b"hello");                     // Hash（64バイト）
let text = h.to_string();                            // base62・86文字（to_base62 / to_base16 も可）
let back: ush512::Hash = text.parse()?;              // base62・base16 のどちらも読める
let many = ush512::hash_many(&[b"a".as_slice(), b"b", b"c"]);

let mut s = ush512::Hasher::new();                   // ストリーミング
s.update(b"hel").update(b"lo");
assert_eq!(s.finalize(), h);

let one = ush512::hash_with_threads(b"hello", 1);    // スレッド数の上限を指定（1 = 呼び出し元のスレッドだけ）
s.update_with_threads(b"more", 4);                   // ストリーミングで最大4スレッド

let mac = ush512::keyed_hash(&[0u8; 64], b"msg");    // 鍵付きハッシュ（MAC）。鍵は64バイト
let key = ush512::derive_key("myapp 2026 session key", b"material");  // 鍵導出。DerivedKey（64バイト）
let long = ush512::derive_key_long("myapp 2026 enc key", b"material", 128);
```

`hash`・`keyed_hash`・`hash_many` は 64KiB 以上の入力を、CPU のコア数までのスレッドに分けて計算します（スレッドは呼び出しごとに作ります）。
大きな入力を同時にたくさんハッシュするサーバーでは、`hash_with_threads`・`keyed_hash_with_threads` で上限を指定してください。
`Hasher::update` は大きな入力をサブツリー単位で、呼び出し元のスレッドで SIMD を使って計算します（`update_with_threads` なら他のスレッドも使います）。
小さく何度も渡すより、大きくまとめて渡すほうがずっと速くなります。

`Hash` は `Eq`（`subtle` crate による定数時間比較。best-effort）・`Hash`・`Display`（base62）・`FromStr`（base62・base16）を実装しています。
`DerivedKey` と `DerivedKeyVec` は破棄時に自動で消去され、表示しても中身は出ません。

JavaScript（ブラウザ・Node.js・Cloudflare Workers）からは、npm の WebAssembly 版 [`ush512-wasm`](../ush512-wasm/README.ja.md) を使います。
アルゴリズムの仕様は [SPEC.md](SPEC.md)（英語）にあります。

## SIMD 実装

| 実装 | CPU | 同時に計算する数 | 自動で選ぶか |
|------|-----|---------------:|--------------|
| `avx512` | x86_64（Intel Xeon の多く、AMD Zen 4 以降） | 8 | 1番目 |
| `avx2` | x86_64（Intel 2013年以降、AMD Zen 以降） | 4 | 2番目 |
| `neon` | aarch64（Apple M シリーズ、AWS Graviton など） | 2 | 選ぶ |
| `portable` | すべての CPU | 1 | 上のどれも使えないとき |
| `sse2`・`simd128` | x86_64・wasm32 | 2 | 選ばない（`portable` より速くならない） |

どの実装でも結果は同じです。使用中の実装は `ushsum --backend` や `ush512::backend::detected()` で確認でき、
`ush512::backend::hash_with` で指定することもできます。

## データベースに保存するとき

**base62 のハッシュは大文字と小文字を区別します**（`a` と `A` は別の値）。バイト単位で比較するカラムに保存してください。

| データベース | カラム定義 |
|--------------|------------|
| MySQL / MariaDB | `hash CHAR(86) CHARACTER SET ascii COLLATE ascii_bin NOT NULL` |
| PostgreSQL | `hash CHAR(86) COLLATE "C" NOT NULL` |
| SQL Server | `hash CHAR(86) COLLATE Latin1_General_100_BIN2 NOT NULL` |
| SQLite | `hash TEXT NOT NULL`（既定の `BINARY` のまま。`NOCASE` を付けないこと） |

64バイトのまま（`BINARY(64)`・`BYTEA`・`BLOB`）保存するのがいちばん小さく済みます。
照合順序を変えられない場合は base16（`--base16` / `to_base16`）を使ってください。

## 注意

- **長さだけ変えた鍵導出は、短い方が長い方の先頭と同じになります。** 用途ごとにコンテキストを変えてください（例: `"myapp 2026 enc key"` と `"myapp 2026 mac key"`）。
- 鍵の消去の対象は、この crate が持っている値です。CPU のレジスタ、コンパイラが作る一時的なコピー、ディスクへのスワップ、利用者が渡した鍵そのものは対象外です。
- 対応 Rust：1.89 以上（AVX-512 の命令を使うため）。

## ライセンス

[Apache License, Version 2.0](LICENSE-APACHE) と [MIT License](LICENSE-MIT) のデュアルライセンスです。どちらかを選んで利用できます。

明示的に別の意思表示をしない限り、Apache-2.0 ライセンスの定義に従ってこのプロジェクトに含めるために意図的に提出された貢献は、追加の条件なしに上記のデュアルライセンスで提供されるものとします。
