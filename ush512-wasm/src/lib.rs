//! # ush512-wasm — WebAssembly build of USH-512 (USH, Unified Scalable Hash)
//!
//! Exposes the `ush512` crate to JavaScript in browsers, Web Workers, Node.js and Cloudflare
//! Workers. Hash values are identical to the Rust and command-line versions.
//!
//! ```js
//! import { hash, hashBytes, hashMany, keyedHash, deriveKey, Hasher, convert, isValid } from "ush512-wasm";
//!
//! hash("hello");                     // base62, 86 chars (strings are hashed as UTF-8)
//! hash(bytes, { base16: true });     // base16, 128 chars (Uint8Array or ArrayBuffer)
//! hashBytes("hello");                // Uint8Array(64)
//! hashMany(["a", "b", "c"]);         // string[]
//! keyedHash(key64, "msg");           // keyed hash (MAC), 64-byte key
//! deriveKey("myapp 2026 session key", material);  // Uint8Array(64)
//! const h = new Hasher(); h.update("hel"); h.update("lo"); h.finalize();
//! convert(text, { base16: true });   // base62 ⇄ base16
//! isValid(text);                     // true / false
//! ```
//!
//! See README.md for details.

use js_sys::{Array, ArrayBuffer, JsString, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

#[wasm_bindgen(typescript_custom_section)]
const TS_TYPES: &'static str = r#"
/** Input to hash: a string (hashed as UTF-8), a Uint8Array or an ArrayBuffer */
export type HashInput = string | Uint8Array | ArrayBuffer;

/**
 * Key derivation. `context` should be a fixed, application-specific string. Returns `length`
 * bytes (an integer from 1 to 4096, default 64). Different lengths are prefixes of each other:
 * use a different context for each purpose.
 *
 * No extra copy is made in WASM memory to return the key: it is copied from the Rust key buffer,
 * which is wiped after use, into the returned Uint8Array. The returned Uint8Array belongs to the
 * caller: overwrite it (`key.fill(0)`) when it is no longer needed.
 */
export function deriveKey(context: string, material: HashInput, length?: number | null): Uint8Array;

/** Output options */
export interface HashOptions {
  /** true = base16 0-9a-f, 128 characters (default: base62 0-9A-Za-z, 86 characters) */
  base16?: boolean;
}
"#;

#[wasm_bindgen]
extern "C" {
    /// string | Uint8Array | ArrayBuffer
    #[wasm_bindgen(typescript_type = "HashInput")]
    pub type HashInput;

    /// Output options (TypeScript type: HashOptions above)
    #[wasm_bindgen(typescript_type = "HashOptions")]
    pub type HashOptions;

    /// Array of inputs
    #[wasm_bindgen(typescript_type = "HashInput[]")]
    pub type HashInputs;
}

/// Hashes the input and returns text: base62 (86 characters, default) or base16 (128 characters)
#[wasm_bindgen]
pub fn hash(input: &HashInput, options: Option<HashOptions>) -> Result<String, JsError> {
    let base16 = read_base16(options.as_ref().map(|o| o.as_ref()))?;
    Ok(render(with_bytes(input, ush512::hash)?, base16))
}

/// Hashes the input and returns the 64 raw bytes
#[wasm_bindgen(js_name = hashBytes)]
pub fn hash_bytes(input: &HashInput) -> Result<Vec<u8>, JsError> {
    Ok(with_bytes(input, ush512::hash)?.as_bytes().to_vec())
}

/// Most inputs `hashMany` accepts in one call
pub const MAX_BATCH_INPUTS: usize = 100_000;
/// Most bytes (all inputs together) `hashMany` accepts in one call: 64 MiB
pub const MAX_BATCH_BYTES: usize = 64 << 20;

/// Hashes many inputs in one call. Each result equals `hash()` of that input.
/// At most 100,000 inputs and 64 MiB in total per call (hash larger data with `hash` or `Hasher`).
#[wasm_bindgen(js_name = hashMany, unchecked_return_type = "string[]")]
pub fn hash_many(inputs: &HashInputs, options: Option<HashOptions>) -> Result<Array, JsError> {
    let base16 = read_base16(options.as_ref().map(|o| o.as_ref()))?;
    let inputs: &JsValue = inputs.as_ref();
    // Only a real array: Array.from() would also accept a string (one input per character),
    // a number or an object (no inputs at all)
    if !Array::is_array(inputs) {
        return Err(JsError::new("inputs must be an array"));
    }
    let items: &Array = inputs.unchecked_ref();
    let count = items.length() as usize;
    if count > MAX_BATCH_INPUTS {
        return Err(JsError::new(&format!(
            "too many inputs: {count} (at most {MAX_BATCH_INPUTS} per call)"
        )));
    }
    let mut data = Vec::with_capacity(count);
    let mut total = 0usize;
    let too_large = || {
        JsError::new(&format!(
            "inputs are too large in total (at most {MAX_BATCH_BYTES} bytes per call)"
        ))
    };
    for (i, v) in items.iter().enumerate() {
        // Check the size before copying the input into WASM memory, so that an oversized batch
        // is refused without allocating it
        if !fits(&v, MAX_BATCH_BYTES - total) {
            return Err(too_large());
        }
        let d = read_input(&v).map_err(|e| JsError::new(&format!("inputs[{i}]: {e}")))?;
        total += d.len();
        if total > MAX_BATCH_BYTES {
            return Err(too_large());
        }
        data.push(d);
    }
    let refs: Vec<&[u8]> = data.iter().map(|d| d.as_slice()).collect();
    let hashes = ush512::hash_many(&refs);
    drop(refs);
    drop(data);
    if hashes.is_empty() {
        return Ok(Array::new());
    }
    let len = if base16 { ush512::BASE16_LEN } else { ush512::BASE62_LEN };
    let cap = (len + 1)
        .checked_mul(hashes.len())
        .ok_or_else(|| JsError::new("too many inputs"))?;
    let mut text = String::with_capacity(cap);
    for (i, h) in hashes.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        text.push_str(&render(*h, base16));
    }
    Ok(JsString::from(text).split("\n"))
}

/// Keyed hash (MAC) with a 64-byte key
#[wasm_bindgen(js_name = keyedHash)]
pub fn keyed_hash(key: &Uint8Array, input: &HashInput, options: Option<HashOptions>) -> Result<String, JsError> {
    let base16 = read_base16(options.as_ref().map(|o| o.as_ref()))?;
    let key = read_key(key)?;
    Ok(render(with_bytes(input, |d| ush512::keyed_hash(&key, d))?, base16))
}

/// Key derivation. `context` should be a fixed, application-specific string. Returns `length`
/// bytes (an integer from 1 to 4096, default 64). Different lengths are prefixes of each other:
/// use a different context for each purpose.
///
/// No extra copy is made in WASM memory to return the key: it is copied from the Rust key buffer
/// (a `DerivedKeyVec`, wiped after use) into the new `Uint8Array`. The returned `Uint8Array`
/// belongs to the caller: overwrite it (`key.fill(0)`) when it is no longer needed.
// The TypeScript declaration is written by hand (TS_TYPES) so that `length` stays optional
#[wasm_bindgen(js_name = deriveKey, skip_typescript)]
pub fn derive_key(context: &str, material: &HashInput, length: Option<JsValue>) -> Result<Uint8Array, JsError> {
    let len = read_key_len(length.as_ref())?;
    let data = Zeroizing::new(read_input(material.as_ref()).map_err(JsError::new)?);
    let key = ush512::derive_key_long(context, &data, len);
    // Not `to_vec()`: a returned Vec would be copied to JavaScript and then freed unwiped
    Ok(Uint8Array::from(key.as_bytes()))
    // `key` (a DerivedKeyVec) is wiped here
}

/// Checks the `length` argument of `deriveKey` before any conversion: JavaScript's `>>> 0` would
/// turn 1.5, 2**32 + 1 or -(2**32) + 1 into a valid-looking length
fn read_key_len(length: Option<&JsValue>) -> Result<usize, JsError> {
    let Some(length) = length.filter(|v| !v.is_undefined() && !v.is_null()) else {
        return Ok(ush512::KEY_LEN);
    };
    let max = ush512::MAX_DERIVED_KEY_LEN;
    let Some(n) = length.as_f64() else {
        return Err(JsError::new(&format!("length must be an integer from 1 to {max}")));
    };
    if n.fract() != 0.0 || !(1.0..=max as f64).contains(&n) {
        return Err(JsError::new(&format!("length must be an integer from 1 to {max}: {n}")));
    }
    Ok(n as usize)
}

/// Streaming hasher
///
/// ```js
/// const h = new Hasher();          // or Hasher.keyed(key64)
/// h.update("hel"); h.update(bytes);
/// h.finalize();                    // base62; h.finalize({ base16: true }); h.finalizeBytes()
/// h.free();                        // optional: wipes a keyed hasher now instead of at GC
/// ```
#[wasm_bindgen]
pub struct Hasher {
    inner: ush512::Hasher,
}

impl Default for Hasher {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl Hasher {
    /// Plain hashing
    #[wasm_bindgen(constructor)]
    pub fn new() -> Hasher {
        Hasher {
            inner: ush512::Hasher::new(),
        }
    }

    /// Keyed hashing (MAC) with a 64-byte key
    pub fn keyed(key: &Uint8Array) -> Result<Hasher, JsError> {
        let key = read_key(key)?;
        Ok(Hasher {
            inner: ush512::Hasher::new_keyed(&key),
        })
    }

    /// Adds input (string as UTF-8, Uint8Array or ArrayBuffer).
    ///
    /// Each string is converted to UTF-8 on its own. Do not split one string into pieces with
    /// `slice()`: a cut between the two halves of a surrogate pair (an emoji, for example) turns
    /// each half into U+FFFD. Encode it first (`new TextEncoder().encode(text)`) and split the bytes.
    pub fn update(&mut self, input: &HashInput) -> Result<(), JsError> {
        let input: &JsValue = input.as_ref();
        if let Some(s) = input.as_string() {
            self.inner.update(s.as_bytes());
        } else {
            self.inner.update(&read_input(input).map_err(JsError::new)?);
        }
        Ok(())
    }

    /// The hash of everything added so far, as text. The hasher can keep being updated
    pub fn finalize(&self, options: Option<HashOptions>) -> Result<String, JsError> {
        let base16 = read_base16(options.as_ref().map(|o| o.as_ref()))?;
        Ok(render(self.inner.finalize(), base16))
    }

    /// The hash of everything added so far, as 64 raw bytes
    #[wasm_bindgen(js_name = finalizeBytes)]
    pub fn finalize_bytes(&self) -> Vec<u8> {
        self.inner.finalize().as_bytes().to_vec()
    }
}

/// Converts a hash between its text forms: to base62 (default) or base16 (`{ base16: true }`).
/// The input form is detected by length (86 or 128 characters)
#[wasm_bindgen]
pub fn convert(text: &str, options: Option<HashOptions>) -> Result<String, JsError> {
    let base16 = read_base16(options.as_ref().map(|o| o.as_ref()))?;
    let h: ush512::Hash = text
        .parse()
        .map_err(|e: ush512::ParseError| JsError::new(&e.to_string()))?;
    Ok(render(h, base16))
}

/// Whether the text is a valid hash (86 base62 or 128 base16 characters)
#[wasm_bindgen(js_name = isValid)]
pub fn is_valid(text: &str) -> bool {
    text.parse::<ush512::Hash>().is_ok()
}

/// Bytes of a hash given as text (base62 or base16)
#[wasm_bindgen(js_name = toBytes)]
pub fn to_bytes(text: &str) -> Result<Vec<u8>, JsError> {
    let h: ush512::Hash = text
        .parse()
        .map_err(|e: ush512::ParseError| JsError::new(&e.to_string()))?;
    Ok(h.as_bytes().to_vec())
}

/// Implementation in use ("portable", or "simd128" when built with SIMD and selected)
#[wasm_bindgen]
pub fn backend() -> String {
    ush512::backend::detected().name().to_string()
}

fn render(h: ush512::Hash, base16: bool) -> String {
    if base16 {
        h.to_base16()
    } else {
        h.to_base62()
    }
}

/// Runs `f` on the input bytes, without copying a string twice
fn with_bytes<T>(input: &HashInput, f: impl FnOnce(&[u8]) -> T) -> Result<T, JsError> {
    let input: &JsValue = input.as_ref();
    match input.as_string() {
        Some(s) => Ok(f(s.as_bytes())),
        None => Ok(f(&read_input(input).map_err(JsError::new)?)),
    }
}

/// Whether the input's byte size (UTF-8 for a string) is at most `room`, without copying it into
/// WASM memory. Values of other types return true and are rejected by `read_input`.
fn fits(v: &JsValue, room: usize) -> bool {
    if let Some(a) = v.dyn_ref::<Uint8Array>() {
        return a.length() as usize <= room;
    }
    if let Some(b) = v.dyn_ref::<ArrayBuffer>() {
        return b.byte_length() as usize <= room;
    }
    let Some(s) = v.dyn_ref::<JsString>() else {
        return true;
    };
    // A UTF-16 code unit becomes 1 to 3 UTF-8 bytes (a surrogate pair, 2 units, becomes 4)
    let units = s.length() as usize;
    if units > room {
        return false;
    }
    if units.saturating_mul(3) <= room {
        return true;
    }
    // In between: count the UTF-8 bytes slice by slice, so at most one small slice is in WASM
    // memory at a time. A slice never ends between the two halves of a surrogate pair.
    const SLICE: u32 = 64 * 1024;
    let (mut start, mut bytes) = (0u32, 0usize);
    while start < units as u32 {
        let mut end = (start + SLICE).min(units as u32);
        // Move the cut only when it falls inside a real pair: a high surrogate followed by a low
        // one. A lone high surrogate (which becomes U+FFFD) must not pull in the next unit, which
        // may itself start a pair.
        if end < units as u32
            && (0xD800..0xDC00).contains(&(s.char_code_at(end - 1) as u32))
            && (0xDC00..0xE000).contains(&(s.char_code_at(end) as u32))
        {
            end += 1;
        }
        bytes += String::from(s.slice(start, end)).len();
        if bytes > room {
            return false;
        }
        start = end;
    }
    true
}

/// The bytes of a string (UTF-8), Uint8Array or ArrayBuffer
fn read_input(v: &JsValue) -> Result<Vec<u8>, &'static str> {
    if let Some(s) = v.as_string() {
        Ok(s.into_bytes())
    } else if let Some(a) = v.dyn_ref::<Uint8Array>() {
        Ok(a.to_vec())
    } else if v.is_instance_of::<ArrayBuffer>() {
        Ok(Uint8Array::new(v).to_vec())
    } else {
        Err("input must be a string, Uint8Array or ArrayBuffer")
    }
}

/// Copies the key straight from JavaScript into a buffer that is wiped when dropped
fn read_key(key: &Uint8Array) -> Result<Zeroizing<[u8; ush512::KEY_LEN]>, JsError> {
    if key.length() as usize != ush512::KEY_LEN {
        return Err(JsError::new(&format!(
            "key must be {} bytes: {}",
            ush512::KEY_LEN,
            key.length()
        )));
    }
    let mut k = Zeroizing::new([0u8; ush512::KEY_LEN]);
    key.copy_to(&mut *k);
    Ok(k)
}

fn read_base16(options: Option<&JsValue>) -> Result<bool, JsError> {
    let Some(options) = options else {
        return Ok(false);
    };
    if options.is_undefined() || options.is_null() {
        return Ok(false);
    }
    if !options.is_object() {
        return Err(JsError::new("options must be an object (e.g. { base16: true })"));
    }
    let v =
        Reflect::get(options, &JsValue::from_str("base16")).map_err(|_| JsError::new("cannot read option base16"))?;
    if v.is_undefined() || v.is_null() {
        Ok(false)
    } else {
        v.as_bool().ok_or_else(|| JsError::new("base16 must be true or false"))
    }
}
