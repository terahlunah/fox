// Fox language support: completion, hover, signature help, `fox check` diagnostics, run/watch/expect
// commands, input selection and a `fox` debug type.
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

const KEYWORDS = ['if', 'else', 'match', 'while', 'for', 'in', 'break', 'continue', 'ret', 'and', 'or', 'not', 'true', 'false', 'nil'];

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

// Longest alternatives first so `..=` is not read as `..` and `==` not as `=`.
const TOKEN_RE = /\$\$|\$\d+|\$|@@?|&\[|\[:|\.\.=|\.\.|\?\?|\*\*=?|\/\/=?|==|!=|<<=|>>=|<<|>>|<=|>=|[-+*\/%|&^]=|[A-Za-z_]\w*|[-+*\/%|&^?.<>=]/g;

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

// Detected tokens whose note is listed under a longer, more readable token.
const NOTE_ALIASES = { '?': '?:', '&[': '&[...]', '[:': '[k: v]' };

/**
 * The note key for an operator token (`$2` shares the `$` note). A `?` that starts a statement is
 * the check statement, not the ternary.
 */
const noteKey = (text, before = '.') =>
  /^\$\d+$/.test(text) ? '$' : text === '?' && /(^|;)\s*$/.test(before) ? '?expr' : NOTE_ALIASES[text] || text;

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
      const assign = /(?:^|;)\s*([A-Za-z_]\w*)\s*(?:\*\*|\/\/|<<|>>|[-+*\/%|&^])?=(?!=)/g;
      while ((m = assign.exec(line)) !== null) add([m[1]], 'assign');
      const destructure = /(?:^|;)\s*\[([^\]=]*)\]\s*=(?!=)/g;
      while ((m = destructure.exec(line)) !== null) add(identsIn(m[1]), 'assign');
      const loop = /\bfor\s+(.+?)\s+in\b/g;
      while ((m = loop.exec(line)) !== null) add(identsIn(m[1]), 'assign');
      // Only a header-looking prefix counts, so `{ c ? a : b` in a block is not a parameter list.
      const header = /\{\s*([\w\s,\[\]?]*?)\s*:/g;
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

/**
 * Parameter label ranges `[start, end]` inside a builtin's `sig` (`name(a: t, f: (x, y) → t) → ret`).
 * Commas inside brackets or a function type's parentheses do not separate parameters.
 */
function paramRanges(sig) {
  const open = sig.indexOf('(');
  const ranges = [];
  let depth = 0;
  let start = open + 1;
  for (let i = open + 1; i < sig.length; i++) {
    const ch = sig[i];
    if (ch === '(' || ch === '[') depth++;
    else if ((ch === ')' || ch === ']') && depth > 0) depth--;
    else if (ch === ')' || (ch === ',' && depth === 0)) {
      if (i > start) ranges.push([start, i]);
      if (ch === ')') break;
      start = i + 2;
    }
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

// ---- run / input / debug helpers ----

/** `.txt` files (absolute paths, sorted by name) in `dir`; empty when the folder is unreadable. */
function listInputCandidates(dir) {
  try {
    return fs
      .readdirSync(dir, { withFileTypes: true })
      .filter((e) => e.isFile() && e.name.toLowerCase().endsWith('.txt'))
      .map((e) => path.join(dir, e.name))
      .sort((a, b) => path.basename(a).localeCompare(path.basename(b)));
  } catch (_) {
    return [];
  }
}

/** Files in `dir` that can hold an expected output: everything but scripts, sorted by name. */
function listExpectedCandidates(dir) {
  try {
    return fs
      .readdirSync(dir, { withFileTypes: true })
      .filter((e) => e.isFile() && !e.name.toLowerCase().endsWith('.fox'))
      .map((e) => path.join(dir, e.name))
      .sort((a, b) => path.basename(a).localeCompare(path.basename(b)));
  } catch (_) {
    return [];
  }
}

/** What to do for a script with no remembered input: use the only candidate, ask among several, or run bare. */
function chooseInput(candidates) {
  if (candidates.length === 1) return { action: 'use', file: candidates[0] };
  return { action: candidates.length > 1 ? 'ask' : 'none' };
}

/** The absolute path of command `name` found on PATH, or `name` itself when it already has a
 * directory or is not found. VS Code's own lookup of a terminal's `shellPath` can fail when its
 * environment spells the variable `PATH` rather than Windows' `Path` (e.g. launched from nushell),
 * and it then silently starts the default shell instead, so the lookup is done here. */
function resolveCommand(name, env = process.env, platform = process.platform) {
  if (path.isAbsolute(name) || name.includes('/') || name.includes('\\')) return name;
  const key = (k) => Object.keys(env).find((e) => e.toUpperCase() === k);
  const dirs = (env[key('PATH')] || '').split(path.delimiter).filter(Boolean);
  const exts =
    platform === 'win32' ? [...(env[key('PATHEXT')] || '.EXE;.CMD;.BAT').split(';').filter(Boolean), ''] : [''];
  for (const dir of dirs) {
    for (const ext of exts) {
      const file = path.join(dir, name + ext);
      try {
        if (fs.statSync(file).isFile()) return file;
      } catch (_) {
        // Not in this directory.
      }
    }
  }
  return name;
}

/** Interpreter arguments; no input file means `$$` is empty. */
const foxArgs = (script, input) => (input ? [script, input] : [script]);

const debugConfigName = (script, input) =>
  input ? `${path.basename(script)} < ${path.basename(input)}` : `${path.basename(script)} (no input)`;

/** One launch configuration per candidate input, plus a no-input one. */
function dynamicConfigs(script, inputs) {
  const make = (input) => ({
    type: 'fox',
    request: 'launch',
    name: debugConfigName(script, input),
    program: script,
    ...(input ? { input } : {}),
  });
  return [...inputs.map(make), make(null)];
}

// Bare environment for tests; the real one is vscode.EventEmitter.
class MiniEmitter {
  constructor() {
    this.listeners = [];
    this.event = (l) => {
      this.listeners.push(l);
      return { dispose: () => (this.listeners = this.listeners.filter((x) => x !== l)) };
    };
  }
  fire(e) {
    this.listeners.slice().forEach((l) => l(e));
  }
  dispose() {
    this.listeners = [];
  }
}

// Replies for requests that expect a body shape; everything else gets an empty success.
const EMPTY_BODIES = {
  threads: { threads: [{ id: 1, name: 'main' }] },
  setBreakpoints: { breakpoints: [] },
  stackTrace: { stackFrames: [], totalFrames: 0 },
  scopes: { scopes: [] },
  variables: { variables: [] },
};

/**
 * A minimal Debug Adapter Protocol server that runs the script and streams its output to the
 * Debug Console. `bin` is the interpreter (a string or a function, read at launch); `spawn` is
 * injectable for tests. The returned object fits `vscode.DebugAdapter`.
 */
function createDebugAdapter({ bin = 'fox', spawn = cp.spawn } = {}) {
  const emitter = vscode ? new vscode.EventEmitter() : new MiniEmitter();
  let seq = 1;
  let child = null;
  let launchArgs = null;
  let done = false;

  const send = (m) => emitter.fire({ seq: seq++, ...m });
  const event = (name, body) => send({ type: 'event', event: name, body });
  const respond = (req, body) =>
    send({ type: 'response', request_seq: req.seq, command: req.command, success: true, body: body || {} });
  const fail = (req, message) =>
    send({ type: 'response', request_seq: req.seq, command: req.command, success: false, message });
  const output = (category, text) => event('output', { category, output: text });
  const finish = (code) => {
    if (done) return;
    done = true;
    event('exited', { exitCode: code });
    event('terminated');
  };

  // Spawned on configurationDone so the client is ready for the output events.
  function start() {
    const { program, input, cwd } = launchArgs;
    const exe = typeof bin === 'function' ? bin() : bin;
    child = spawn(exe, foxArgs(program, input), { cwd, windowsHide: true });
    child.stdin && child.stdin.end();
    child.stdout.setEncoding('utf8');
    child.stderr.setEncoding('utf8');
    child.stdout.on('data', (d) => output('stdout', d));
    child.stderr.on('data', (d) => output('stderr', d));
    child.on('error', (e) => {
      output('stderr', `error: cannot run \`${exe}\`: ${e.message}\n`);
      finish(1);
    });
    // `close`, not `exit`: it fires after the pipes drain, so no output arrives after `terminated`.
    child.on('close', (code) => finish(code === null ? 1 : code));
  }

  function handleMessage(msg) {
    if (!msg || msg.type !== 'request') return;
    switch (msg.command) {
      case 'initialize':
        respond(msg, { supportsConfigurationDoneRequest: true, supportsTerminateRequest: true });
        event('initialized');
        break;
      case 'launch': {
        const a = msg.arguments || {};
        if (!a.program) return fail(msg, 'Fox: no "program" to run');
        const cwd = path.dirname(a.program);
        // A relative input is taken from the script's folder, matching the `cwd` it runs in.
        launchArgs = { program: a.program, input: a.input ? path.resolve(cwd, a.input) : null, cwd };
        respond(msg);
        break;
      }
      case 'configurationDone':
        respond(msg);
        if (launchArgs && !child) start();
        break;
      case 'terminate':
      case 'disconnect':
        respond(msg);
        if (msg.command === 'disconnect') done = true;
        if (child) child.kill();
        break;
      default:
        respond(msg, EMPTY_BODIES[msg.command]);
    }
  }

  return { onDidSendMessage: emitter.event, handleMessage, dispose: () => child && child.kill() };
}

// ---- docs ----

function loadDocs() {
  const data = JSON.parse(fs.readFileSync(path.join(__dirname, 'fox-docs.json'), 'utf8'));
  return {
    builtins: new Map(data.builtins.map((b) => [b.name, b])),
    // An operator entry may list several tokens that share its doc (`== !=`).
    notes: new Map(data.notes.flatMap((n) => (n.kind === 'Operators' ? n.token.split(' ') : [n.token]).map((t) => [t, n]))),
  };
}

// ---- VS Code glue ----

/** The configured fox binary, resolved on PATH; shared by diagnostics, formatting and running. */
const foxBin = () => resolveCommand(vscode.workspace.getConfiguration('fox').get('path') || 'fox');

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
        const note = docs.notes.get(noteKey(tok.text, doc.lineAt(pos.line).text.slice(0, tok.start)));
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

  // `fox fmt -` is layout-only; on a syntax error it exits non-zero and no edit is made (the
  // diagnostics already show the error).
  const formatting = vscode.languages.registerDocumentFormattingEditProvider(selector, {
    provideDocumentFormattingEdits(doc) {
      const bin = foxBin();
      return new Promise((resolve) => {
        const child = cp.execFile(bin, ['fmt', '-'], { timeout: 10000, maxBuffer: 64 * 1024 * 1024 }, (err, stdout) => {
          if (err || stdout === doc.getText()) return resolve([]);
          const all = new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length));
          resolve([vscode.TextEdit.replace(all, stdout)]);
        });
        child.stdin.on('error', () => {});
        child.stdin.end(doc.getText());
      });
    },
  });
  context.subscriptions.push(completion, hover, signature, formatting, ...startDiagnostics());
  activateRunning(context);
}

// ---- run, watch, input selection and debugging ----

function activateRunning(context) {
  const inputKey = (script) => 'fox.input:' + script;
  const state = context.workspaceState;

  const activeFox = () => {
    const ed = vscode.window.activeTextEditor;
    return ed && ed.document.languageId === 'fox' && ed.document.uri.scheme === 'file' ? ed.document : null;
  };

  // '' is a remembered "no input"; undefined means the user never chose.
  const remembered = (script) => {
    const v = state.get(inputKey(script));
    return v === '' || (v && fs.existsSync(v)) ? v : undefined;
  };

  /** The input a run would use without prompting; `ask` when several candidates need a choice. */
  function currentInput(script) {
    const r = remembered(script);
    if (r !== undefined) return { file: r || null };
    const c = chooseInput(listInputCandidates(path.dirname(script)));
    return c.action === 'use' ? { file: c.file } : c.action === 'ask' ? { ask: true } : { file: null };
  }

  /** Quick pick over the folder's `.txt` files; resolves to the chosen file, `''` for none, undefined if cancelled. */
  async function pickInput(script) {
    const items = [
      ...listInputCandidates(path.dirname(script)).map((f) => ({ label: path.basename(f), file: f })),
      { label: '(no input)', file: '' },
      { label: 'Browse…', browse: true },
    ];
    const picked = await vscode.window.showQuickPick(items, { placeHolder: `Input for ${path.basename(script)}` });
    if (!picked) return undefined;
    let file = picked.file;
    if (picked.browse) {
      const uris = await vscode.window.showOpenDialog({ defaultUri: vscode.Uri.file(path.dirname(script)), canSelectMany: false });
      if (!uris || !uris.length) return undefined;
      file = uris[0].fsPath;
    }
    await state.update(inputKey(script), file);
    updateStatus();
    return file;
  }

  /** The input file for `script` (null for none), prompting when ambiguous; undefined if the user cancelled. */
  async function resolveInput(script) {
    const cur = currentInput(script);
    if (!cur.ask) return cur.file;
    const picked = await pickInput(script);
    return picked === undefined ? undefined : picked || null;
  }

  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);
  status.command = 'fox.selectInput';
  status.tooltip = 'Fox: select input file';
  function updateStatus() {
    const doc = activeFox();
    if (!doc) return status.hide();
    const cur = currentInput(doc.uri.fsPath);
    status.text = cur.ask ? '$(file) choose input…' : cur.file ? `$(file) ${path.basename(cur.file)}` : '$(file) no input';
    status.show();
  }

  /** The active fox document, saved, with its input; null (after telling the user) when not runnable.
   * `ask` always shows the input pick (the "With Input…" commands). */
  async function prepare(ask = false) {
    const doc = activeFox();
    if (!doc) {
      vscode.window.showWarningMessage('Fox: open a saved .fox file first.');
      return null;
    }
    if (doc.isDirty && !(await doc.save())) return null;
    const script = doc.uri.fsPath;
    const input = ask ? await pickInput(script).then((f) => (f === undefined ? undefined : f || null)) : await resolveInput(script);
    return input === undefined ? null : { script, input };
  }

  let running = null;
  const quoted = (value) => ({ value, quoting: vscode.ShellQuoting.Strong });

  async function run(ask = false) {
    const target = await prepare(ask === true);
    if (!target) return;
    if (running) running.terminate();
    // A task takes an argument array, so VS Code does the quoting for the user's shell (PowerShell, cmd, POSIX).
    const exec = new vscode.ShellExecution(quoted(foxBin()), foxArgs(target.script, target.input).map(quoted), {
      cwd: path.dirname(target.script),
    });
    const task = new vscode.Task({ type: 'fox' }, vscode.TaskScope.Global, 'Fox', 'fox', exec, ['$fox', '$fox-check']);
    task.presentationOptions = {
      reveal: vscode.TaskRevealKind.Always,
      panel: vscode.TaskPanelKind.Shared,
      clear: true,
      focus: false,
      showReuseMessage: false,
    };
    running = await vscode.tasks.executeTask(task);
  }

  // One watch at a time: watching another script (or changing the watched script's input) replaces it.
  let watcher = null; // { script, term }

  function startWatch(script, input) {
    if (watcher) watcher.term.dispose();
    // shellPath + shellArgs start the binary directly: no shell, so no quoting.
    const term = vscode.window.createTerminal({
      name: `Fox watch: ${path.basename(script)}`,
      shellPath: foxBin(),
      shellArgs: ['watch', ...foxArgs(script, input)],
      cwd: path.dirname(script),
    });
    watcher = { script, term };
    term.show(true);
  }

  async function watch(ask = false) {
    const target = await prepare(ask === true);
    if (target) startWatch(target.script, target.input);
  }

  // Expect has its own remembered input (usually the puzzle example) and expected file, so a plain
  // run or watch can keep using the real input. Its watch is separate from the plain one: both can run.
  const expectInputKey = (script) => 'fox.expectInput:' + script;
  const expectedKey = (script) => 'fox.expected:' + script;
  let expectWatcher = null; // { script, term }

  async function pickFile(placeHolder, dir, files) {
    const items = [...files.map((f) => ({ label: path.basename(f), file: f })), { label: 'Browse…', browse: true }];
    const picked = await vscode.window.showQuickPick(items, { placeHolder });
    if (!picked) return undefined;
    if (!picked.browse) return picked.file;
    const uris = await vscode.window.showOpenDialog({ defaultUri: vscode.Uri.file(dir), canSelectMany: false });
    return uris && uris.length ? uris[0].fsPath : undefined;
  }

  /** Asks for the expect input and expected file and remembers them; undefined if cancelled. */
  async function pickExpect(script) {
    const dir = path.dirname(script);
    const input = await pickFile(`Example input for ${path.basename(script)}`, dir, listInputCandidates(dir));
    if (input === undefined) return undefined;
    const others = listExpectedCandidates(dir).filter((f) => f !== input);
    const expected = await pickFile(`Expected output for ${path.basename(script)} < ${path.basename(input)}`, dir, others);
    if (expected === undefined) return undefined;
    await state.update(expectInputKey(script), input);
    await state.update(expectedKey(script), expected);
    return { input, expected };
  }

  /** The remembered pair while both files exist, else a fresh pick (always with `ask`). */
  async function resolveExpect(script, ask) {
    const input = state.get(expectInputKey(script));
    const expected = state.get(expectedKey(script));
    if (!ask && input && expected && fs.existsSync(input) && fs.existsSync(expected)) return { input, expected };
    return pickExpect(script);
  }

  async function prepareExpect(ask) {
    const doc = activeFox();
    if (!doc) {
      vscode.window.showWarningMessage('Fox: open a saved .fox file first.');
      return null;
    }
    if (doc.isDirty && !(await doc.save())) return null;
    const script = doc.uri.fsPath;
    const files = await resolveExpect(script, ask);
    return files ? { script, ...files } : null;
  }

  async function expect(ask = false) {
    const target = await prepareExpect(ask === true);
    if (!target) return;
    if (running) running.terminate();
    const args = ['expect', target.script, target.input, target.expected];
    const exec = new vscode.ShellExecution(quoted(foxBin()), args.map(quoted), { cwd: path.dirname(target.script) });
    const task = new vscode.Task({ type: 'fox' }, vscode.TaskScope.Global, 'Fox', 'fox', exec, ['$fox', '$fox-check']);
    task.presentationOptions = {
      reveal: vscode.TaskRevealKind.Always,
      panel: vscode.TaskPanelKind.Shared,
      clear: true,
      focus: false,
      showReuseMessage: false,
    };
    running = await vscode.tasks.executeTask(task);
  }

  async function watchExpect(ask = false) {
    const target = await prepareExpect(ask === true);
    if (!target) return;
    if (expectWatcher) expectWatcher.term.dispose();
    const term = vscode.window.createTerminal({
      name: `Fox expect: ${path.basename(target.script)}`,
      shellPath: foxBin(),
      shellArgs: ['expect', '-w', target.script, target.input, target.expected],
      cwd: path.dirname(target.script),
    });
    expectWatcher = { script: target.script, term };
    term.show(true);
  }

  async function selectInput() {
    const doc = activeFox();
    if (!doc) return vscode.window.showWarningMessage('Fox: open a saved .fox file first.');
    const script = doc.uri.fsPath;
    const picked = await pickInput(script);
    if (picked !== undefined && watcher && watcher.script === script) startWatch(script, picked || null);
  }

  // F5 without a launch.json: fill from the active editor, as `fox.run` would.
  const initialProvider = {
    async resolveDebugConfiguration(_folder, config) {
      if (!config.type && !config.request && !config.name) {
        const target = await prepare();
        if (!target) return undefined;
        return {
          type: 'fox',
          request: 'launch',
          name: debugConfigName(target.script, target.input),
          program: target.script,
          ...(target.input ? { input: target.input } : {}),
        };
      }
      if (!config.program) {
        const doc = activeFox();
        if (!doc) {
          vscode.window.showWarningMessage('Fox: no "program" set and no .fox file is active.');
          return undefined;
        }
        config.program = doc.uri.fsPath;
      }
      return config;
    },
  };
  const dynamicProvider = {
    provideDebugConfigurations() {
      const doc = activeFox();
      return doc ? dynamicConfigs(doc.uri.fsPath, listInputCandidates(path.dirname(doc.uri.fsPath))) : [];
    },
  };

  context.subscriptions.push(
    status,
    vscode.commands.registerCommand('fox.run', () => run()),
    vscode.commands.registerCommand('fox.watch', () => watch()),
    vscode.commands.registerCommand('fox.watchWithInput', () => watch(true)),
    vscode.commands.registerCommand('fox.runWithInput', () => run(true)),
    vscode.commands.registerCommand('fox.selectInput', selectInput),
    vscode.commands.registerCommand('fox.expect', () => expect()),
    vscode.commands.registerCommand('fox.watchExpect', () => watchExpect()),
    vscode.commands.registerCommand('fox.watchExpectWithInput', () => watchExpect(true)),
    vscode.window.onDidChangeActiveTextEditor(updateStatus),
    vscode.workspace.onDidOpenTextDocument(updateStatus),
    vscode.window.onDidCloseTerminal((t) => {
      if (watcher && watcher.term === t) watcher = null;
      if (expectWatcher && expectWatcher.term === t) expectWatcher = null;
    }),
    vscode.tasks.onDidEndTask((e) => {
      if (e.execution === running) running = null;
    }),
    vscode.debug.registerDebugConfigurationProvider('fox', initialProvider),
    vscode.debug.registerDebugConfigurationProvider('fox', dynamicProvider, vscode.DebugConfigurationProviderTriggerKind.Dynamic),
    vscode.debug.registerDebugAdapterDescriptorFactory('fox', {
      createDebugAdapterDescriptor: () => new vscode.DebugAdapterInlineImplementation(createDebugAdapter({ bin: foxBin })),
    })
  );
  updateStatus();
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
    const bin = foxBin();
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

module.exports = {
  activate,
  deactivate,
  maskLine,
  tokenAt,
  noteKey,
  scanIdentifiers,
  findCall,
  paramRanges,
  parseDiagnostics,
  listInputCandidates,
  resolveCommand,
  chooseInput,
  foxArgs,
  debugConfigName,
  dynamicConfigs,
  createDebugAdapter,
};
