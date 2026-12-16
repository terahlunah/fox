"use strict";

const KEYWORDS = new Set(["if", "else", "match", "while", "for", "in", "break", "continue", "ret", "and", "or", "not"]);
const CONSTS = new Set(["true", "false", "nil"]);
const TYPES = new Set(["num", "str", "bool", "nil", "list", "dict", "set", "range", "fn", "any", "iter"]);
const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;

let BUILTIN_NAMES = new Set();

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const span = (cls, s) => `<span class="${cls}">${esc(s)}</span>`;

// ---- Fox tokenizer (mirrors editors/vscode/syntaxes/fox.tmLanguage.json) ----

const TOKEN =
  /(#.*)|(0x[0-9a-fA-F]+|0b[01]+|\d+\.\d+|\d+)|(\$\$)|(\$\d*)|([A-Za-z_][A-Za-z0-9_]*)|(&\[|\?\?|\.\.=|\.\.|\*\*=?|\/\/=?|[-+*/%|&^]=|<<=|>>=|<<|>>|==|!=|<=|>=|[-+*/%|&^<>=?:])/y;

function highlight(src) {
  let out = "";
  let i = 0;
  while (i < src.length) {
    const ch = src[i];
    if (ch === '"') {
      const [html, next] = scanString(src, i);
      out += html;
      i = next;
      continue;
    }
    // `@` and `@@` mark print and dbg statements; they have no other use, so they are styled like `print`.
    if (ch === "@") {
      const len = src[i + 1] === "@" ? 2 : 1;
      out += span("t-i", src.slice(i, i + len));
      i += len;
      continue;
    }
    // A `?` that starts a line is the check statement (the ternary never does), styled like `@`.
    if (ch === "?" && src[i + 1] !== "?" && /^\s*$/.test(src.slice(src.lastIndexOf("\n", i - 1) + 1, i))) {
      out += span("t-i", ch);
      i++;
      continue;
    }
    TOKEN.lastIndex = i;
    const m = TOKEN.exec(src);
    if (!m) {
      out += esc(ch);
      i++;
      continue;
    }
    const [text, comment, num, input, param, ident, op] = m;
    if (comment) out += span("t-c", text);
    else if (num) out += span("t-n", text);
    else if (input) out += span("t-i", text);
    else if (param) out += span("t-p", text);
    else if (ident) {
      if (KEYWORDS.has(text)) out += span("t-k", text);
      else if (CONSTS.has(text)) out += span("t-k2", text);
      // Output is the only effect a script has: mark it like the input `$$`.
      else if (text === "print" || text === "dbg") out += span("t-i", text);
      else if (BUILTIN_NAMES.has(text)) out += span("t-f", text);
      else out += esc(text);
    } else if (op) out += span("t-o", text);
    i += text.length;
  }
  return out;
}

// A string literal with escapes and `{expr}` interpolation highlighted as code.
function scanString(src, start) {
  let html = '<span class="t-s">"';
  let i = start + 1;
  while (i < src.length) {
    const c = src[i];
    if (c === "\\" && i + 1 < src.length) {
      html += esc(src.slice(i, i + 2));
      i += 2;
    } else if (c === '"') {
      return [html + '"</span>', i + 1];
    } else if (c === "{") {
      let depth = 1;
      let j = i + 1;
      while (j < src.length && depth > 0) {
        if (src[j] === "{") depth++;
        else if (src[j] === "}") depth--;
        j++;
      }
      const inner = src.slice(i + 1, depth === 0 ? j - 1 : j);
      html += `{</span>${highlight(inner)}<span class="t-s">${depth === 0 ? "}" : ""}`;
      i = j;
    } else {
      html += esc(c);
      i++;
    }
  }
  return [html + "</span>", i];
}

function highlightShell(src) {
  return src.split("\n").map((l) => (l.startsWith("#") ? span("t-c", l) : esc(l))).join("\n");
}

// `name(p: type, ...) → type`: name, params and types get their own classes.
function highlightSig(sig) {
  let first = true;
  return sig.replace(/([A-Za-z_]\w*)|(→)|([\s\S])/g, (m, id, arrow, other, at) => {
    if (id) {
      // The name is already the card title: keep it plain here so it doesn't compete.
      if (first) {
        first = false;
        return esc(id);
      }
      if (/^\??:/.test(sig.slice(at + id.length))) return span("t-p", id);
      return TYPES.has(id) ? span("t-t", id) : esc(id);
    }
    if (arrow) return span("t-o", arrow);
    return esc(other);
  });
}

// Doc text with backtick code spans rendered as highlighted <code>.
function renderDoc(text) {
  return text
    .split(/(`[^`]*`)/)
    .map((part) => (part.length > 1 && part.startsWith("`") ? `<code>${highlight(part.slice(1, -1))}</code>` : esc(part)))
    .join("");
}

function splitExample(ex) {
  const k = ex.indexOf("  # ");
  return k < 0 ? [ex, ""] : [ex.slice(0, k), ex.slice(k + 4)];
}

function codeBox(codeHtml, label, extraClass = "") {
  return `<div class="codebox"><pre class="${extraClass}"><code>${codeHtml}</code></pre>${label}</div>`;
}

// ---- tour: snippets are static HTML generated from site/tour/*.fox (tests/cases.rs) ----

function highlightError(text) {
  return text
    .split("\n")
    .map((l) => {
      if (l.startsWith("error:")) return span("e-head", l);
      if (/^\[line \d+\] /.test(l)) return span("e-loc", l);
      if (l.startsWith("✗ check")) return span("e-check", l);
      if (/^\s*-->/.test(l)) return span("e-loc", l);
      if (/^\s*= hint:/.test(l)) return span("e-hint", l);
      if (/[\^-]{2,}|\^/.test(l) && /^\s*\|/.test(l)) return span("e-mark", l);
      return esc(l);
    })
    .join("\n");
}

// Tabs are plain links to the panels, so without JavaScript the tour (or the recipes page) is one
// long page.
function setupTour() {
  const tour = document.querySelector(".tour");
  if (!tour) return;
  const links = [...tour.querySelectorAll(".tabs a")];
  const show = (id) => {
    const panel = id && tour.querySelector(`.panel#${CSS.escape(id)}`);
    if (!panel) return false;
    for (const p of tour.querySelectorAll(".panel")) p.classList.toggle("active", p === panel);
    for (const a of links) {
      if (a.hash === "#" + id) a.setAttribute("aria-current", "true");
      else a.removeAttribute("aria-current");
    }
    return true;
  };
  tour.querySelector(".tabs").addEventListener("click", (e) => {
    const a = e.target.closest("a");
    if (!a) return;
    e.preventDefault();
    show(a.hash.slice(1));
    history.replaceState(null, "", a.hash);
  });
  if (show(location.hash.slice(1))) tour.scrollIntoView();
  else if (!tour.querySelector(".panel.active")) show(tour.querySelector(".panel")?.id);
}

// ---- hero ----

function runHero() {
  const code = document.getElementById("hero-code");
  const out = document.getElementById("hero-out");
  const script = code.textContent;
  if (reduceMotion) {
    code.innerHTML = highlight(script);
    out.classList.add("in");
    return;
  }
  code.innerHTML = '<span class="cursor"></span>';
  let n = 0;
  const step = () => {
    n++;
    code.innerHTML = highlight(script.slice(0, n)) + '<span class="cursor"></span>';
    if (n < script.length) {
      setTimeout(step, 28 + Math.random() * 40);
    } else {
      setTimeout(() => {
        code.innerHTML = highlight(script);
        out.classList.add("in");
      }, 350);
    }
  };
  setTimeout(step, 500);
}

// ---- playground: re-runs the script as it or its input changes, like `fox watch` ----

const PG_KEY = "fox-playground";

// A `.fox` case file: the script, then `#== name` blocks of `# `-prefixed lines.
function parseCase(text) {
  const [script, ...blocks] = text.replace(/\r\n/g, "\n").split(/^#== /m);
  const input = blocks.find((b) => b.startsWith("input\n")) || "input\n";
  const lines = input.slice(6).split("\n").map((l) => l.replace(/^# ?/, ""));
  return { code: script.trimEnd() + "\n", input: lines.join("\n").trimEnd() + "\n" };
}

async function loadExample() {
  const res = await fetch("tour/hero.fox");
  return res.ok ? parseCase(await res.text()) : { code: "", input: "" };
}

// ` · 3 checks` or ` · 1/3 checks failed`, as in the `fox watch` footer.
function checksNote({ run, failed }) {
  if (!run) return "";
  return failed ? ` · ${failed}/${run} checks failed` : ` · ${plural(run, "check", "checks")}`;
}

function formatMs(ms) {
  return ms < 1 ? "<1 ms" : ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(2)} s`;
}

async function setupPlayground() {
  const code = document.getElementById("pg-code");
  const input = document.getElementById("pg-input");
  const hl = document.getElementById("pg-hl");
  const out = document.getElementById("pg-out");
  const status = document.getElementById("pg-status");
  let worker = null;
  let busy = false;
  let runId = 0;
  let timer = 0;
  let slow = 0;

  const setStatus = (text, cls) => {
    status.textContent = text;
    status.className = "status " + (cls || "");
  };
  const paint = () => {
    // The trailing newline keeps the last line's height when the script ends with an empty line.
    hl.innerHTML = highlight(code.value) + "\n";
    syncScroll();
  };
  // A transform rather than scrolling the overlay: the textarea's scrollbars give it a larger
  // scroll range than the overlay, which has none.
  const syncScroll = () => {
    hl.style.transform = `translate(${-code.scrollLeft}px, ${-code.scrollTop}px)`;
  };
  const startWorker = () => {
    worker = new Worker("worker.js");
    worker.onmessage = ({ data }) => data.id === runId && show(data);
  };
  const show = (r) => {
    busy = false;
    clearTimeout(slow);
    out.classList.remove("stale");
    if (r.failed) {
      out.firstChild.textContent = `Could not load the interpreter (${r.failed}).`;
      setStatus("unavailable", "bad");
      return;
    }
    let text = r.out;
    if (r.trap === "stack") text += "error: recursion too deep for the browser\n  = hint: the playground allows about a thousand nested calls; the fox CLI allows 100 000\n";
    else if (r.trap) text += `error: the interpreter crashed (${r.trap})\n  = hint: please report it with this script on GitHub\n`;
    out.firstChild.innerHTML = text ? highlightError(text) : '<span class="t-c">no output</span>';
    const ok = r.code === 0 && !r.trap;
    const head = r.trap === "stack" ? "too deep" : r.trap ? "crashed" : ok ? "ok" : `exit ${r.code}`;
    setStatus(`${head}${checksNote(r.checks)} · ${formatMs(r.ms)}`, ok ? "good" : "bad");
  };
  const run = () => {
    clearTimeout(timer);
    localStorage.setItem(PG_KEY, JSON.stringify({ code: code.value, input: input.value }));
    // A script still running (perhaps forever) is stopped: only the latest edit matters.
    if (busy) {
      worker.terminate();
      startWorker();
    }
    busy = true;
    worker.postMessage({ id: ++runId, src: code.value, input: input.value });
    clearTimeout(slow);
    slow = setTimeout(() => {
      setStatus("running…", "");
      out.classList.add("stale");
    }, 200);
  };
  const schedule = () => {
    clearTimeout(timer);
    timer = setTimeout(run, 250);
  };

  code.addEventListener("input", () => {
    paint();
    schedule();
  });
  code.addEventListener("scroll", syncScroll);
  input.addEventListener("input", schedule);
  code.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      run();
    } else if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey && !e.altKey) {
      // execCommand keeps the edit in the textarea's undo history.
      e.preventDefault();
      document.execCommand("insertText", false, "    ");
    }
  });
  document.getElementById("pg-reset").addEventListener("click", async () => {
    const ex = await loadExample();
    if ((code.value === ex.code && input.value === ex.input) || confirm("Replace the script and input with the example?")) {
      code.value = ex.code;
      input.value = ex.input;
      paint();
      run();
    }
  });

  const share = document.getElementById("pg-share");
  share.addEventListener("click", () => {
    const url = shareHash(code.value, input.value).then((hash) => {
      const u = new URL(location.href);
      u.hash = hash;
      return u.href;
    });
    // A ClipboardItem takes the pending text: Safari refuses a write made after an await.
    const copied = window.ClipboardItem
      ? navigator.clipboard.write([new ClipboardItem({ "text/plain": url.then((t) => new Blob([t], { type: "text/plain" })) })])
      : url.then((t) => navigator.clipboard.writeText(t));
    copied.then(() => {
      share.textContent = "Link copied";
      setTimeout(() => (share.textContent = "Share"), 1400);
    });
  });
  // A shared link is imported once: it replaces the saved state and leaves the address bar, so
  // reloading after an edit keeps the edit.
  const fromHash = async () => {
    const shared = await parseShareHash(location.hash).catch(() => null);
    if (!shared) return false;
    code.value = shared.code;
    input.value = shared.input;
    history.replaceState(null, "", location.pathname + location.search);
    paint();
    run();
    return true;
  };
  window.addEventListener("hashchange", fromHash);

  startWorker();
  if (await fromHash()) return;
  let saved = null;
  try {
    saved = JSON.parse(localStorage.getItem(PG_KEY));
  } catch {}
  const start = saved && typeof saved.code === "string" ? saved : await loadExample();
  code.value = start.code;
  input.value = start.input || "";
  paint();
  run();
}

// Share links are `#z=` and the deflated JSON `{code, input}` in base64url. `#code=...&input=...`
// (URL-encoded text) is read too, so a person or an agent can write a link by hand.
async function shareHash(code, input) {
  const stream = new Blob([JSON.stringify({ code, input })]).stream().pipeThrough(new CompressionStream("deflate-raw"));
  const bytes = new Uint8Array(await new Response(stream).arrayBuffer());
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return "z=" + btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function parseShareHash(hash) {
  const p = new URLSearchParams(hash.slice(1));
  if (p.has("code")) return { code: p.get("code"), input: p.get("input") || "" };
  if (!p.has("z")) return null;
  const bin = atob(p.get("z").replace(/-/g, "+").replace(/_/g, "/"));
  const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  const { code, input } = JSON.parse(await new Response(stream).text());
  return typeof code === "string" ? { code, input: typeof input === "string" ? input : "" } : null;
}

// ---- reference ----

let DATA = null;
const state = { q: "", group: "" };

// Language groups come first: they are short, and a reader needs them before the library.
const NOTE_GROUPS = ["Keywords", "Operators", "Syntax"];
const NOTE_PREFIX = { Keywords: "k-", Operators: "op-", Syntax: "syn-" };
const SYMBOL_WORDS = {
  "+": "plus", "-": "minus", "*": "star", "/": "slash", "%": "percent", "=": "eq", "!": "bang", "<": "lt", ">": "gt",
  "|": "pipe", "&": "amp", "^": "caret", "?": "q", ".": "dot", ":": "colon", "$": "dollar", "@": "at", "[": "lbracket",
  "]": "rbracket", "{": "lbrace", "}": "rbrace", '"': "quote", "#": "hash", " ": "_",
};

// An id made of letters, digits and hyphens: each symbol of the token becomes a word (`??` is `q-q`).
function slug(token) {
  return [...token].map((c) => (/[A-Za-z0-9]/.test(c) ? c : SYMBOL_WORDS[c] || "x")).join("-").replace(/-?_-?/g, "_");
}

function entriesFromDocs(docs) {
  const builtins = docs.builtins.map((b) => ({
    id: "b-" + b.name,
    name: b.name,
    group: b.area,
    sig: b.sig,
    lifts: b.lifts,
    doc: b.lifts ? b.doc.replace(/ Maps over lists\.$/, "") : b.doc,
    example: b.example,
  }));
  const notes = docs.notes.map((n) => ({
    id: NOTE_PREFIX[n.kind] + slug(n.token),
    name: n.token,
    group: n.kind,
    sig: "",
    lifts: false,
    doc: n.doc,
    example: n.example,
  }));
  return [...notes, ...builtins];
}

function cardHtml(e) {
  const [code, res] = splitExample(e.example);
  return `<article class="b" id="${e.id}">
    <header>
      <span class="name">${esc(e.name)}</span>
      ${e.lifts ? '<span class="badge" title="Applied to every element when the first argument is a list">maps over lists</span>' : ""}
      <a class="perm" href="#${e.id}" aria-label="Permalink to ${esc(e.name)}">#</a>
      <span class="badge area">${esc(e.group)}</span>
    </header>
    ${e.sig ? `<div class="sig">${highlightSig(e.sig)}</div>` : ""}
    <div class="doc">${renderDoc(e.doc)}</div>
    <div class="ex"><pre><code>${highlight(code)}${res ? `<span class="res">  # <b>${esc(res)}</b></span>` : ""}</code></pre>
      <a class="copy run-link" href="${esc(playUrl(exampleScript(code, res), ""))}" aria-label="Run ${esc(e.name)} example in the playground" title="Run in playground">${ICON_PLAY}</a>
      <button class="copy" type="button" aria-label="Copy example" title="Copy" data-copy="${esc(code)}">${ICON_COPY}</button></div>
  </article>`;
}

// Name prefix > name substring > fuzzy name > sig > doc; every query word must match.
function scoreWord(w, name, rest) {
  if (name === w) return 120;
  if (name.startsWith(w)) return 100;
  if (name.includes(w)) return 70;
  if (w.length >= 3 && isSubsequence(w, name)) return 40;
  if (rest.sig.includes(w)) return 25;
  if (rest.doc.includes(w)) return 10;
  return 0;
}

function isSubsequence(w, s) {
  let i = 0;
  for (const c of s) if (c === w[i] && ++i === w.length) return true;
  return false;
}

function score(words, e) {
  const rest = { sig: e.sig.toLowerCase(), doc: e.doc.toLowerCase() };
  let total = 0;
  for (const w of words) {
    const s = scoreWord(w, e.name.toLowerCase(), rest);
    if (!s) return 0;
    total += s;
  }
  return total;
}

const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

function summary() {
  const count = (g) => DATA.entries.filter((e) => e.group === g).length;
  return [
    plural(DATA.entries.filter((e) => e.sig).length, "builtin", "builtins"),
    plural(count("Keywords"), "keyword", "keywords"),
    plural(count("Operators"), "operator", "operators"),
    plural(count("Syntax"), "syntax entry", "syntax entries"),
  ].join(", ");
}

function render() {
  const words = state.q.toLowerCase().split(/\s+/).filter(Boolean);
  let list = DATA.entries.map((e) => ({ e, s: words.length ? score(words, e) : 1 }));
  if (state.group) list = list.filter((x) => x.e.group === state.group);
  list = list.filter((x) => x.s > 0);
  if (words.length) list.sort((a, c) => c.s - a.s || a.e.name.localeCompare(c.e.name));

  const root = document.getElementById("results");
  if (words.length) {
    root.innerHTML = `<div class="bgrid">${list.map((x) => cardHtml(x.e)).join("")}</div>`;
  } else {
    let html = "";
    for (const group of DATA.groups) {
      const items = list.filter((x) => x.e.group === group);
      if (items.length) html += `<h3 class="area-h">${esc(group)}</h3><div class="bgrid">${items.map((x) => cardHtml(x.e)).join("")}</div>`;
    }
    root.innerHTML = html;
  }

  document.getElementById("count").textContent = words.length || state.group ? plural(list.length, "result", "results") : summary();
  if (!list.length) root.innerHTML = '<div class="empty">Nothing matches. Try a shorter query or clear the filter.</div>';
  if (words.length) for (const w of words) markAll(document.getElementById("reference"), w);
}

// Wraps matches in <mark>, touching text nodes only so highlighted markup survives.
function markAll(scope, word) {
  const targets = scope.querySelectorAll(".b .name, .b .sig, .b .doc");
  const re = new RegExp(word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
  for (const t of targets) {
    const walker = document.createTreeWalker(t, NodeFilter.SHOW_TEXT);
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    for (const node of nodes) {
      if (node.parentElement.closest("mark") || !re.test(node.data)) continue;
      re.lastIndex = 0;
      const frag = document.createDocumentFragment();
      let last = 0;
      for (const m of node.data.matchAll(re)) {
        frag.append(node.data.slice(last, m.index));
        const mk = document.createElement("mark");
        mk.textContent = m[0];
        frag.append(mk);
        last = m.index + m[0].length;
      }
      frag.append(node.data.slice(last));
      node.replaceWith(frag);
    }
  }
}

function buildChips() {
  const box = document.getElementById("chips");
  document.getElementById("toc")?.remove(); // the chips replace the static table of contents
  const mk = (group, label) => `<button class="chip" type="button" data-group="${esc(group)}" aria-pressed="${state.group === group}">${esc(label)}</button>`;
  box.innerHTML = mk("", "All") + DATA.groups.map((g) => mk(g, g)).join("");
}

function revealFromHash() {
  const id = decodeURIComponent(location.hash.slice(1));
  if (!/^(b-|k-|op-|syn-)/.test(id)) return;
  let el = document.getElementById(id);
  if (!el) {
    state.q = "";
    state.group = "";
    document.getElementById("q").value = "";
    buildChips();
    render();
    el = document.getElementById(id);
  }
  if (!el) return;
  el.scrollIntoView({ block: "center", behavior: reduceMotion ? "auto" : "smooth" });
  el.classList.add("flash");
  setTimeout(() => el.classList.remove("flash"), 2200);
}

// Both pages need the builtin names, for highlighting.
async function loadDocs() {
  try {
    const res = await fetch("fox-docs.json");
    if (!res.ok) throw new Error(res.status);
    DATA = await res.json();
  } catch {
    return false;
  }
  DATA.entries = entriesFromDocs(DATA);
  DATA.groups = [...NOTE_GROUPS, ...new Set(DATA.builtins.map((b) => b.area))];
  BUILTIN_NAMES = new Set(DATA.builtins.map((b) => b.name));
  return true;
}

function initReference(loaded) {
  if (!loaded) {
    document.getElementById("count").textContent = "Could not load fox-docs.json. Run `just site` to serve the site.";
    return false;
  }
  buildChips();
  render();

  const q = document.getElementById("q");
  q.addEventListener("input", () => {
    state.q = q.value;
    render();
  });
  document.getElementById("chips").addEventListener("click", (e) => {
    const chip = e.target.closest(".chip");
    if (!chip) return;
    state.group = chip.dataset.group;
    buildChips();
    render();
  });
  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA)$/.test(document.activeElement.tagName);
    if ((e.key === "/" && !typing) || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k")) {
      e.preventDefault();
      q.focus();
      q.select();
    } else if (e.key === "Escape" && document.activeElement === q) {
      q.value = state.q = "";
      render();
      q.blur();
    }
  });
  return true;
}

// Lucide icons "copy" and "check" (ISC License, Copyright (c) Lucide Contributors), inlined.
const ICON_ATTRS = 'width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"';
const ICON_COPY = `<svg ${ICON_ATTRS}><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>`;
const ICON_CHECK = `<svg ${ICON_ATTRS}><path d="M20 6 9 17l-5-5"/></svg>`;
// Lucide "play".
const ICON_PLAY = `<svg ${ICON_ATTRS}><path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 20z"/></svg>`;

// ---- run in playground: snippet links in the plain `#code=` form, which the playground reads ----

function playUrl(code, input) {
  const p = new URLSearchParams({ code });
  if (input) p.set("input", input);
  return "playground.html#" + p;
}

// A reference example is `setup; last` with its result as a comment: the playground prints `last`.
function exampleScript(code, res) {
  const k = code.lastIndexOf(";");
  const [setup, last] = k < 0 ? ["", code] : [code.slice(0, k).trim() + "\n", code.slice(k + 1).trim()];
  return `${setup}@ ${last}${res ? "  # " + res : ""}\n`;
}

// Tour, recipe and hero snippets: the script and the input shown under it. Runs before
// highlighting and the hero animation, which rewrite the code.
function addPlayLinks() {
  for (const box of document.querySelectorAll(".codebox")) {
    const pre = box.querySelector("pre[data-fox], #hero-code");
    const bar = box.querySelector(".bar");
    if (!pre || !bar) continue;
    const label = [...box.querySelectorAll(".label")].find((l) => l.textContent === "input");
    const input = label?.nextElementSibling?.textContent ?? "";
    const code = pre.textContent.trimEnd() + "\n";
    bar.insertAdjacentHTML(
      "beforeend",
      `<a class="run-link" href="${esc(playUrl(code, input && input + "\n"))}" aria-label="Run in the playground" title="Run in playground">${ICON_PLAY}</a>`,
    );
  }
}

function copyHandler(e) {
  const btn = e.target.closest(".copy");
  if (!btn) return;
  navigator.clipboard.writeText(btn.dataset.copy).then(() => {
    btn.innerHTML = ICON_CHECK;
    btn.classList.add("done");
    btn.setAttribute("aria-label", "Copied");
    setTimeout(() => {
      btn.innerHTML = ICON_COPY;
      btn.classList.remove("done");
      btn.setAttribute("aria-label", "Copy example");
    }, 1400);
  });
}

// ---- page chrome ----

function setupReveal() {
  const els = document.querySelectorAll(".reveal");
  if (reduceMotion || !("IntersectionObserver" in window)) {
    els.forEach((e) => e.classList.add("in"));
    return;
  }
  const io = new IntersectionObserver(
    (entries) => {
      for (const en of entries) {
        if (en.isIntersecting) {
          en.target.classList.add("in");
          io.unobserve(en.target);
        }
      }
    },
    { rootMargin: "0px 0px -8% 0px" },
  );
  els.forEach((e) => io.observe(e));
}

async function main() {
  setupReveal();
  addPlayLinks();
  // Names must be known before any code block is highlighted.
  const loaded = await loadDocs();
  const onReference = !!document.getElementById("reference");
  const ok = onReference && initReference(loaded);
  document.querySelectorAll("pre[data-fox]").forEach((p) => (p.innerHTML = `<code>${highlight(p.textContent)}</code>`));
  document.querySelectorAll("pre[data-sh]").forEach((p) => {
    const text = p.textContent;
    p.innerHTML = `<code>${highlightShell(text)}</code>`;
    if (p.hasAttribute("data-copy")) {
      p.parentElement.classList.add("copyable");
      p.insertAdjacentHTML("afterend", `<button class="copy" type="button" aria-label="Copy command" title="Copy" data-copy="${esc(text)}">${ICON_COPY}</button>`);
    }
  });
  document.addEventListener("click", copyHandler);
  document.querySelectorAll("pre.err").forEach((p) => (p.innerHTML = `<code>${highlightError(p.textContent)}</code>`));
  setupTour();
  if (document.getElementById("hero-code")) runHero();
  if (document.getElementById("pg-code")) setupPlayground();
  if (ok) {
    revealFromHash();
    window.addEventListener("hashchange", revealFromHash);
  }
}

main();
