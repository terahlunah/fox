// Fox language support: completion, hover, signature help and `fox check` diagnostics.
// Plain CommonJS with no build step; the pure helpers are exported so they can be tested in node.
'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');
const cp = require('child_process');
const crypto = require('crypto');

// Absent when the helpers are loaded outside VS Code (tests).
let vscode = null;
try {
  vscode = require('vscode');
} catch (_) {
  /* not running inside VS Code */
}

const KEYWORDS = ['if', 'else', 'while', 'for', 'in', 'break', 'continue', 'and', 'or', 'not', 'true', 'false', 'nil'];

// ---- pure helpers ----

/**
 * Blanks out comments and string text (keeping `{expr}` interpolations, which are code) so that
 * regex scans do not see them. The result has the same length as the input.
 */
function maskLine(line) {
  let out = '';
  let inStr = false;
  let depth = 0;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (!inStr) {
      if (ch === '#') {
        out += ' '.repeat(line.length - i);
        break;
      }
      if (ch === '"') {
        inStr = true;
        out += ' ';
      } else {
        out += ch;
      }
    } else if (ch === '\\') {
      out += i + 1 < line.length ? '  ' : ' ';
      i++;
    } else if (depth === 0) {
      if (ch === '"') inStr = false;
      else if (ch === '{') depth = 1;
      out += ' ';
    } else {
      if (ch === '{') depth++;
      else if (ch === '}') depth--;
      out += depth === 0 ? ' ' : ch;
    }
  }
  return out;
}

const maskText = (text) => text.split('\n').map(maskLine).join('\n');

// Longest alternatives first so `..=` is not read as `..`.
const TOKEN_RE = /\$\$|\$\d+|\$|@\[|\[:|\.\.=|\.\.|\?\?|\*\*|\/\/|[A-Za-z_]\w*|[\/%|&^?.]/g;

/** The token covering `col` (0-based) in `line`: `{text, start, end, kind}` or null. */
function tokenAt(line, col) {
  const masked = maskLine(line);
  TOKEN_RE.lastIndex = 0;
  let m;
  while ((m = TOKEN_RE.exec(masked)) !== null) {
    const start = m.index;
    const end = start + m[0].length;
    if (col >= start && col < end) {
      const text = m[0];
      // The dot of a float literal is not a member access.
      if (text === '.' && /\d/.test(line[start - 1] || '') && /\d/.test(line[end] || '')) return null;
      const kind = /^[A-Za-z_]/.test(text) ? 'word' : 'op';
      return { text, start, end, kind };
    }
    if (start > col) break;
  }
  return null;
}

/** The note key for an operator token (`$2` shares the `$1` note). */
const noteKey = (text) => (/^\$\d+$/.test(text) ? '$1' : text);

const identsIn = (s) => (s.match(/[A-Za-z_]\w*/g) || []).filter((n) => n !== '_' && !KEYWORDS.includes(n));

/**
 * Names bound in `text`: assignment targets (plain and destructuring), `for` patterns and lambda
 * parameters. Each is `{name, line, kind}` (0-based line) in document order.
 */
function scanIdentifiers(text) {
  const found = [];
  maskText(text)
    .split('\n')
    .forEach((line, ln) => {
      const add = (names, kind) => names.forEach((name) => found.push({ name, line: ln, kind }));
      let m;
      const assign = /(?:^|;)\s*([A-Za-z_]\w*)\s*(?:\*\*|\/\/|[-+*\/%|&^])?=(?!=)/g;
      while ((m = assign.exec(line)) !== null) add([m[1]], 'assign');
      const destructure = /(?:^|;)\s*\[([^\]=]*)\]\s*=(?!=)/g;
      while ((m = destructure.exec(line)) !== null) add(identsIn(m[1]), 'assign');
      const loop = /\bfor\s+(.+?)\s+in\b/g;
      while ((m = loop.exec(line)) !== null) add(identsIn(m[1]), 'assign');
      // Only a header-looking prefix counts, so `{ c ? a : b` in a block is not a parameter list.
      const header = /\{\s*([\w\s,\[\]]*?)\s*:/g;
      while ((m = header.exec(line)) !== null) add(identsIn(m[1]), 'param');
    });
  return found;
}

/**
 * The call enclosing `offset` in `text`, found by scanning back over the masked source:
 * `{name, active, method}` where `active` counts the commas before the cursor and `method` is
 * true for `x.name(`. Null outside any named call.
 */
function findCall(text, offset) {
  const masked = maskText(text);
  const limit = Math.max(0, offset - 4000);
  let depth = 0;
  let commas = 0;
  for (let i = offset - 1; i >= limit; i--) {
    const ch = masked[i];
    if (ch === ')' || ch === ']' || ch === '}') depth++;
    else if (ch === '(' || ch === '[' || ch === '{') {
      if (depth > 0) {
        depth--;
        continue;
      }
      if (ch === '(') {
        const m = /([A-Za-z_]\w*)$/.exec(masked.slice(Math.max(0, i - 64), i));
        if (m) {
          const before = masked.slice(0, i - m[1].length);
          const method = before.endsWith('.') && !before.endsWith('..');
          return { name: m[1], active: commas, method };
        }
      }
      // A grouping paren or a list/lambda: its commas are not the enclosing call's.
      commas = 0;
    } else if (ch === ',' && depth === 0) commas++;
  }
  return null;
}

/** Parameter label ranges `[start, end]` inside a builtin's `sig` (`name(a, b) → ret`). */
function paramRanges(sig) {
  const open = sig.indexOf('(');
  const close = sig.indexOf(')');
  const ranges = [];
  let pos = open + 1;
  for (const p of sig.slice(open + 1, close).split(', ')) {
    if (p) ranges.push([pos, pos + p.length]);
    pos += p.length + 2;
  }
  return ranges;
}

/**
 * Parses `fox check` output (rustc-like blocks) into
 * `{line, col, endCol, severity, message}` with 0-based line/col. The span width is the first
 * `^` run under the reported line; without one the diagnostic is empty and the caller widens it.
 */
function parseDiagnostics(output) {
  const lines = output.replace(/\r\n/g, '\n').split('\n');
  const diags = [];
  let cur = null;
  for (let i = 0; i < lines.length; i++) {
    const head = /^(error|warning): (.*)$/.exec(lines[i]);
    if (head) {
      cur = { severity: head[1], message: head[2], line: 0, col: 0, endCol: 0, located: false };
      diags.push(cur);
      continue;
    }
    if (!cur) continue;
    const loc = /^\s*--> (.*):(\d+):(\d+)\s*$/.exec(lines[i]);
    if (loc && !cur.located) {
      cur.located = true;
      cur.line = Number(loc[2]) - 1;
      cur.col = Number(loc[3]) - 1;
      cur.endCol = cur.col;
      continue;
    }
    const src = /^\s*(\d+) \| /.exec(lines[i]);
    if (src && Number(src[1]) - 1 === cur.line && cur.endCol === cur.col) {
      const ann = /^\s*\| (.*)$/.exec(lines[i + 1] || '');
      const run = ann && /\^+/.exec(ann[1]);
      if (run) cur.endCol = cur.col + run[0].length;
      continue;
    }
    const hint = /^\s*= hint: (.*)$/.exec(lines[i]);
    if (hint) cur.message += '\nhint: ' + hint[1];
  }
  return diags.filter((d) => d.located).map(({ located, ...d }) => d);
}

// ---- docs ----

function loadDocs() {
  const data = JSON.parse(fs.readFileSync(path.join(__dirname, 'fox-docs.json'), 'utf8'));
  return {
    builtins: new Map(data.builtins.map((b) => [b.name, b])),
    notes: new Map(data.notes.map((n) => [n.token, n])),
  };
}

// ---- VS Code glue ----

function activate(context) {
  const docs = loadDocs();
  const selector = { language: 'fox' };
  const md = (build) => {
    const s = new vscode.MarkdownString();
    build(s);
    return s;
  };
  const builtinDoc = (b) =>
    md((s) => {
      s.appendCodeblock(b.sig, 'fox');
      s.appendMarkdown(b.doc + '\n');
      s.appendCodeblock(b.example, 'fox');
    });

  // Completion
  const completion = vscode.languages.registerCompletionItemProvider(
    selector,
    {
      provideCompletionItems(doc, pos) {
        const prefix = doc.lineAt(pos.line).text.slice(0, pos.character);
        const afterDot = /(^|[^.])\.\w*$/.test(prefix);
        const rank = afterDot ? { b: '0', v: '1', k: '2' } : { v: '0', b: '1', k: '2' };
        const items = [];
        for (const b of docs.builtins.values()) {
          const it = new vscode.CompletionItem(b.name, vscode.CompletionItemKind.Function);
          it.detail = b.sig;
          it.documentation = builtinDoc(b);
          it.sortText = rank.b + b.name;
          items.push(it);
        }
        for (const name of new Set(scanIdentifiers(doc.getText()).map((d) => d.name))) {
          if (docs.builtins.has(name)) continue;
          const it = new vscode.CompletionItem(name, vscode.CompletionItemKind.Variable);
          it.sortText = rank.v + name;
          items.push(it);
        }
        for (const k of KEYWORDS) {
          const it = new vscode.CompletionItem(k, vscode.CompletionItemKind.Keyword);
          const note = docs.notes.get(k);
          if (note) it.documentation = md((s) => s.appendMarkdown(note.doc));
          it.sortText = rank.k + k;
          items.push(it);
        }
        return items;
      },
    },
    '.'
  );

  // Hover
  const hover = vscode.languages.registerHoverProvider(selector, {
    provideHover(doc, pos) {
      const tok = tokenAt(doc.lineAt(pos.line).text, pos.character);
      if (!tok) return null;
      const range = new vscode.Range(pos.line, tok.start, pos.line, tok.end);
      if (tok.kind === 'op') {
        const note = docs.notes.get(noteKey(tok.text));
        return note ? new vscode.Hover(md((s) => s.appendMarkdown(note.doc)), range) : null;
      }
      const b = docs.builtins.get(tok.text);
      if (b) return new vscode.Hover(builtinDoc(b), range);
      const note = docs.notes.get(tok.text);
      if (note) return new vscode.Hover(md((s) => s.appendMarkdown(note.doc)), range);
      const def = scanIdentifiers(doc.getText()).find((d) => d.name === tok.text);
      if (!def) return null;
      const what = def.kind === 'param' ? 'parameter' : 'assigned';
      return new vscode.Hover(
        md((s) => {
          s.appendMarkdown(`${what} at line ${def.line + 1}`);
          s.appendCodeblock(doc.lineAt(def.line).text.trim(), 'fox');
        }),
        range
      );
    },
  });

  // Signature help
  const signature = vscode.languages.registerSignatureHelpProvider(
    selector,
    {
      provideSignatureHelp(doc, pos) {
        const call = findCall(doc.getText(), doc.offsetAt(pos));
        const b = call && docs.builtins.get(call.name);
        if (!b) return null;
        const ranges = paramRanges(b.sig);
        const info = new vscode.SignatureInformation(b.sig, builtinDoc(b));
        info.parameters = ranges.map((r) => new vscode.ParameterInformation(r));
        const help = new vscode.SignatureHelp();
        help.signatures = [info];
        help.activeSignature = 0;
        // A method call supplies the receiver, the first parameter.
        help.activeParameter = Math.min(call.active + (call.method ? 1 : 0), ranges.length - 1);
        return help;
      },
    },
    '(',
    ','
  );

  context.subscriptions.push(completion, hover, signature, ...startDiagnostics());
}

/** `fox check` on open, save and (debounced) edit, run on a temp copy so unsaved text is checked. */
function startDiagnostics() {
  const collection = vscode.languages.createDiagnosticCollection('fox');
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fox-check-'));
  const timers = new Map();
  const runs = new Map(); // uri -> sequence number, so a slow stale check never overwrites a newer one
  let warned = false;

  const tmpFile = (doc) => path.join(tmpDir, crypto.createHash('md5').update(doc.uri.toString()).digest('hex') + '.fox');

  function check(doc) {
    if (doc.languageId !== 'fox') return;
    const key = doc.uri.toString();
    const seq = (runs.get(key) || 0) + 1;
    runs.set(key, seq);
    const file = tmpFile(doc);
    fs.writeFileSync(file, doc.getText());
    const bin = vscode.workspace.getConfiguration('fox').get('path') || 'fox';
    cp.execFile(bin, ['check', file], { timeout: 10000 }, (err, stdout, stderr) => {
      if (runs.get(key) !== seq) return;
      if (err && (err.code === 'ENOENT' || err.code === 'EACCES')) {
        if (!warned) {
          warned = true;
          vscode.window.setStatusBarMessage(`Fox: cannot run \`${bin}\`; set "fox.path" to enable diagnostics`, 15000);
        }
        return;
      }
      const lines = doc.getText().split('\n');
      const diags = parseDiagnostics(stderr + stdout).map((d) => {
        const text = lines[d.line] || '';
        let end = d.endCol;
        if (end <= d.col) {
          // No underline to size from: extend to the end of the word, at least one character.
          end = d.col + 1;
          while (end < text.length && /\w/.test(text[end])) end++;
        }
        const diag = new vscode.Diagnostic(
          new vscode.Range(d.line, d.col, d.line, end),
          d.message,
          d.severity === 'warning' ? vscode.DiagnosticSeverity.Warning : vscode.DiagnosticSeverity.Error
        );
        diag.source = 'fox';
        return diag;
      });
      collection.set(doc.uri, diags);
    });
  }

  function schedule(doc) {
    const key = doc.uri.toString();
    clearTimeout(timers.get(key));
    timers.set(key, setTimeout(() => check(doc), 300));
  }

  vscode.workspace.textDocuments.forEach(check);
  return [
    collection,
    vscode.workspace.onDidOpenTextDocument(check),
    vscode.workspace.onDidSaveTextDocument(check),
    vscode.workspace.onDidChangeTextDocument((e) => schedule(e.document)),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      collection.delete(doc.uri);
      runs.delete(doc.uri.toString());
      fs.rm(tmpFile(doc), { force: true }, () => {});
    }),
    { dispose: () => fs.rm(tmpDir, { recursive: true, force: true }, () => {}) },
  ];
}

function deactivate() {}

module.exports = { activate, deactivate, maskLine, tokenAt, noteKey, scanIdentifiers, findCall, paramRanges, parseDiagnostics };
