"use strict";
// Runs scripts for the playground off the page's thread, so the page can stop a script that
// does not end by terminating this worker. fox.wasm is built by `just wasm` (src/wasm.rs).

const module = fetch("fox.wasm")
  .then((r) => {
    if (!r.ok) throw new Error(`fox.wasm: ${r.status}`);
    return r.arrayBuffer();
  })
  .then((bytes) => WebAssembly.compile(bytes));

// A fresh instance per run: a trap (such as a stack overflow) leaves an instance unusable.
async function run(src, input) {
  const x = (await WebAssembly.instantiate(await module, {})).exports;
  const enc = new TextEncoder();
  const put = (s) => {
    const b = enc.encode(s);
    const p = x.alloc(b.length);
    new Uint8Array(x.memory.buffer, p, b.length).set(b);
    return [p, b.length];
  };
  const [sp, sl] = put(src);
  const [ip, il] = put(input);
  const t0 = performance.now();
  let code = null;
  let trap = null;
  try {
    code = x.run(sp, sl, ip, il);
  } catch (e) {
    trap = e instanceof RangeError ? "stack" : String(e);
  }
  const ms = performance.now() - t0;
  const out = new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.output_ptr(), x.output_len()));
  return { code, trap, out, ms, checks: { run: x.checks_run(), failed: x.checks_failed() } };
}

onmessage = async ({ data }) => {
  try {
    postMessage({ id: data.id, ...(await run(data.src, data.input)) });
  } catch (e) {
    postMessage({ id: data.id, failed: String(e.message || e) });
  }
};
