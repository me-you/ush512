// Example: ush512-wasm on Cloudflare Workers
//
//   cd example/cloudflare
//   npx wrangler dev
//   curl --data-binary @file.bin http://localhost:8787/          → hash of the request body
//   curl "http://localhost:8787/?text=hello&base16=1"            → hash of a query string
//
// Notes
// - Use the web build ("ush512-wasm/web" from npm, pkg/web here); the bundler build does not work on Cloudflare
// - Importing the .wasm gives a WebAssembly.Module; pass it to initSync
import { initSync, hash, Hasher, isValid, convert } from "../../pkg/web/ush512_wasm.js";
import wasmModule from "../../pkg/web/ush512_wasm_bg.wasm";

initSync({ module: wasmModule });

export default {
  async fetch(request) {
    const url = new URL(request.url);
    const q = url.searchParams;
    const options = { base16: q.has("base16") };

    // /check?hash=...  validate and show both text forms
    if (url.pathname === "/check") {
      const h = q.get("hash") ?? "";
      if (!isValid(h)) return Response.json({ valid: false }, { status: 400 });
      return Response.json({ valid: true, base62: convert(h), base16: convert(h, { base16: true }) });
    }

    // ?text=...  hash a string
    if (q.has("text")) return Response.json({ hash: hash(q.get("text"), options) });

    // POST body: streamed in pieces, so large uploads are not buffered whole
    if (!request.body) return Response.json({ error: "send a body or ?text=" }, { status: 400 });
    const hasher = new Hasher();
    let bytes = 0;
    for await (const chunk of request.body) {
      hasher.update(chunk);
      bytes += chunk.length;
    }
    const result = hasher.finalize(options);
    hasher.free();
    return Response.json({ hash: result, bytes });
  },
};
