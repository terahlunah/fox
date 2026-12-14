"use strict";

// Repository URL for the GitHub links; empty hides them.
const REPO_URL = "https://github.com/terahlunah/fox";
const REPO_BRANCH = "main";

const KEYWORDS = new Set(["if", "else", "while", "for", "in", "break", "continue", "and", "or", "not"]);
const CONSTS = new Set(["true", "false", "nil"]);
const TYPES = new Set(["num", "str", "bool", "nil", "list", "dict", "set", "range", "fn", "any", "iter"]);
const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;

let BUILTIN_NAMES = new Set();

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const span = (cls, s) => `<span class="${cls}">${esc(s)}</span>`;

// ---- Fox tokenizer (mirrors editors/vscode/syntaxes/fox.tmLanguage.json) ----

const TOKEN =
  /(#.*)|(0x[0-9a-fA-F]+|0b[01]+|\d+\.\d+|\d+)|(\$\$)|(\$\d*)|([A-Za-z_][A-Za-z0-9_]*)|(@\[|\?\?|\.\.=|\.\.|\*\*|\/\/|[-+*/|&]=|==|!=|<=|>=|[-+*/%|&^<>=?:])/y;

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
      if (first) {
        first = false;
        return span("t-f", id);
      }
      if (sig[at + id.length] === ":") return span("t-p", id);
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

// ---- tour snippets: site/tour/*.fox in the golden-test format ----

function parseGolden(text) {
  const blocks = { script: "" };
  let cur = "script";
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const m = /^#== (\w+)/.exec(line);
    if (m) {
      cur = m[1];
      blocks[cur] = "";
    } else if (cur === "script") {
      blocks.script += line + "\n";
    } else {
      blocks[cur] += line.replace(/^# ?/, "") + "\n";
    }
  }
  blocks.script = blocks.script.trimEnd();
  for (const k of ["input", "output", "error"]) if (k in blocks) blocks[k] = blocks[k].replace(/\n$/, "");
  return blocks;
}

function highlightError(text) {
  return text
    .split("\n")
    .map((l) => {
      if (l.startsWith("error:")) return span("e-head", l);
      if (/^\s*-->/.test(l)) return span("e-loc", l);
      if (/^\s*= hint:/.test(l)) return span("e-hint", l);
      if (/[\^-]{2,}|\^/.test(l) && /^\s*\|/.test(l)) return span("e-mark", l);
      return esc(l);
    })
    .join("\n");
}

async function renderTour(el) {
  const name = el.dataset.tour;
  try {
    const res = await fetch(`tour/${name}.fox`);
    if (!res.ok) throw new Error(res.status);
    const g = parseGolden(await res.text());
    let html = `<div class="codebox"><div class="bar"><b>${esc(name)}.fox</b></div>`;
    html += `<pre><code>${highlight(g.script)}</code></pre>`;
    if (g.input != null) html += `<div class="label">input</div><pre class="out"><code>${esc(g.input)}</code></pre>`;
    if (g.output != null) html += `<div class="label">output</div><pre class="out"><code>${esc(g.output)}</code></pre>`;
    if (g.error != null) html += `<div class="label">error</div><pre class="err"><code>${highlightError(g.error)}</code></pre>`;
    el.innerHTML = html + "</div>";
  } catch {
    el.innerHTML = `<p class="noscript">Could not load <code>tour/${esc(name)}.fox</code>. Serve the site over HTTP (<code>just site</code>).</p>`;
  }
}

// ---- hero ----

async function runHero() {
  const code = document.getElementById("hero-code");
  const out = document.getElementById("hero-out");
  const resEl = document.getElementById("hero-res");
  let g;
  try {
    g = parseGolden(await (await fetch("tour/hero.fox")).text());
  } catch {
    code.textContent = "Serve the site over HTTP to see the demo.";
    return;
  }
  resEl.textContent = g.output;
  if (reduceMotion) {
    code.innerHTML = highlight(g.script);
    out.classList.add("in");
    return;
  }
  let n = 0;
  const step = () => {
    n++;
    code.innerHTML = highlight(g.script.slice(0, n)) + '<span class="cursor"></span>';
    if (n < g.script.length) {
      setTimeout(step, 28 + Math.random() * 40);
    } else {
      setTimeout(() => {
        code.innerHTML = highlight(g.script);
        out.classList.add("in");
      }, 350);
    }
  };
  setTimeout(step, 500);
}

// ---- reference ----

let DATA = null;
const state = { q: "", area: "" };
const bid = (name) => "b-" + name;

function cardHtml(b) {
  const [code, res] = splitExample(b.example);
  const doc = b.lifts ? b.doc.replace(/ Maps over lists\.$/, "") : b.doc;
  return `<article class="b" id="${bid(b.name)}" data-name="${esc(b.name)}">
    <header>
      <span class="name">${esc(b.name)}</span>
      ${b.lifts ? '<span class="badge" title="Applied to every element when the first argument is a list">maps over lists</span>' : ""}
      <a class="perm" href="#${bid(b.name)}" aria-label="Permalink to ${esc(b.name)}">#</a>
      <span class="badge area">${esc(b.area)}</span>
    </header>
    <div class="sig">${highlightSig(b.sig)}</div>
    <div class="doc">${renderDoc(doc)}</div>
    <div class="ex"><pre><code>${highlight(code)}${res ? `<span class="res">  # <b>${esc(res)}</b></span>` : ""}</code></pre>
      <button class="copy" type="button" data-copy="${esc(code)}">Copy</button></div>
  </article>`;
}

function noteHtml(n, i) {
  return `<div class="note" id="n-${i}"><code>${esc(n.token)}</code><div class="d">${renderDoc(n.doc)}</div></div>`;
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

function score(words, name, sig, doc) {
  let total = 0;
  for (const w of words) {
    const s = scoreWord(w, name.toLowerCase(), { sig: sig.toLowerCase(), doc: doc.toLowerCase() });
    if (!s) return 0;
    total += s;
  }
  return total;
}

function render() {
  const words = state.q.toLowerCase().split(/\s+/).filter(Boolean);
  let list = DATA.builtins.map((b) => ({ b, s: words.length ? score(words, b.name, b.sig, b.doc) : 1 }));
  if (state.area) list = list.filter((x) => x.b.area === state.area);
  list = list.filter((x) => x.s > 0);
  if (words.length) list.sort((a, c) => c.s - a.s || a.b.name.localeCompare(c.b.name));

  const notes = DATA.notes
    .map((n, i) => ({ n, i, s: words.length ? score(words, n.token, "", n.doc) : 1 }))
    .filter((x) => x.s > 0 && !state.area);
  if (words.length) notes.sort((a, c) => c.s - a.s);

  const root = document.getElementById("results");
  if (words.length) {
    root.innerHTML = `<div class="bgrid">${list.map((x) => cardHtml(x.b)).join("")}</div>`;
  } else {
    let html = "";
    for (const area of DATA.areas) {
      const items = list.filter((x) => x.b.area === area);
      if (items.length) html += `<h3 class="area-h">${esc(area)}</h3><div class="bgrid">${items.map((x) => cardHtml(x.b)).join("")}</div>`;
    }
    root.innerHTML = html;
  }
  const notesEl = document.getElementById("notes");
  notesEl.innerHTML = notes.map((x) => noteHtml(x.n, x.i)).join("");
  document.getElementById("notes-h").hidden = notesEl.hidden = !notes.length;

  const total = list.length + notes.length;
  document.getElementById("count").textContent = words.length || state.area ? `${total} result${total === 1 ? "" : "s"}` : `${DATA.builtins.length} builtins, ${DATA.notes.length} syntax notes`;
  if (!total) root.innerHTML = '<div class="empty">Nothing matches. Try a shorter query or clear the area filter.</div>';
  if (words.length) for (const w of words) markAll(document.getElementById("reference"), w);
}

// Wraps matches in <mark>, touching text nodes only so highlighted markup survives.
function markAll(scope, word) {
  const targets = scope.querySelectorAll(".b .name, .b .sig, .b .doc, .note");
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
  const mk = (label, area) => `<button class="chip" type="button" data-area="${esc(area)}" aria-pressed="${state.area === area}">${esc(label)}</button>`;
  box.innerHTML = mk("All", "") + DATA.areas.map((a) => mk(a, a)).join("");
}

function revealFromHash() {
  const id = decodeURIComponent(location.hash.slice(1));
  if (!/^(b-|n-)/.test(id)) return;
  let el = document.getElementById(id);
  if (!el) {
    state.q = "";
    state.area = "";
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

async function initReference() {
  try {
    const res = await fetch("fox-docs.json");
    if (!res.ok) throw new Error(res.status);
    DATA = await res.json();
  } catch {
    document.getElementById("count").textContent = "Could not load fox-docs.json. Run `just site` to serve the site.";
    return false;
  }
  DATA.areas = [...new Set(DATA.builtins.map((b) => b.area))];
  BUILTIN_NAMES = new Set(DATA.builtins.map((b) => b.name));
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
    state.area = chip.dataset.area;
    buildChips();
    render();
  });
  document.getElementById("results").addEventListener("click", copyHandler);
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

function copyHandler(e) {
  const btn = e.target.closest(".copy");
  if (!btn) return;
  navigator.clipboard.writeText(btn.dataset.copy).then(() => {
    btn.textContent = "Copied";
    setTimeout(() => (btn.textContent = "Copy"), 1400);
  });
}

// ---- page chrome ----

function setupRepoLinks() {
  for (const a of document.querySelectorAll("[data-repo]")) {
    if (!REPO_URL) continue;
    const path = a.dataset.repoPath;
    a.href = path ? `${REPO_URL}/blob/${REPO_BRANCH}/${path}` : REPO_URL;
    a.hidden = false;
  }
}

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
  setupRepoLinks();
  setupReveal();
  // Names must be known before any code block is highlighted.
  const ok = await initReference();
  document.querySelectorAll("pre[data-fox]").forEach((p) => (p.innerHTML = `<code>${highlight(p.textContent)}</code>`));
  document.querySelectorAll("pre[data-sh]").forEach((p) => (p.innerHTML = `<code>${highlightShell(p.textContent)}</code>`));
  document.querySelectorAll("[data-tour]").forEach(renderTour);
  runHero();
  if (ok) revealFromHash();
  window.addEventListener("hashchange", revealFromHash);
}

main();
