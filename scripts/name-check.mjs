#!/usr/bin/env node
// HERDR REA M09 (S1): the old-name check. Fails when the 0.8.0 product name ("Herdr REA",
// "herdr-rea", "herdr_rea", "HerdrREA", "Herdr-REA") is left in the tracked tree outside the
// reviewed allow-list in scripts/name-check.allow.json:
//   - paths: history and records (evidence, old milestone reports, CHANGELOG history), test
//     tooling, the M09 plan and name check, vendor code;
//   - tokens: kept identifiers (owner decisions 2026-11-29: core sessions, keyring names,
//     CasaOS app id, container and data folders) and the upstream-sync markers "HERDR REA";
//   - history: a file's lines after a heading (CHANGELOG entries for 0.8.0 and earlier);
//   - inline: a line holding "name-check: keep (<reason>)" (a kept compat id; a bare mark
//     without a reason allows nothing).
// Comment lines in code files (doc comments included: no crate here derives --help from them)
// are reported as "comment" and fail only with --strict, since users never see them.
//
//   node scripts/name-check.mjs [--root DIR] [--allow FILE] [--strict] [--report] [--json FILE] [--quiet]
//
// Exit 0 = clean (or --report), 1 = old names found, 2 = usage or allow-list error.
// Read-only: it never changes a file. Tests: node --test scripts/name-check.test.mjs
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, statSync, writeFileSync, existsSync } from "node:fs";
import { join, relative, resolve, dirname, sep } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Every spelling of the 0.8.0 name: Herdr REA, herdr-rea, herdr_rea, HerdrREA, Herdr-REA, HERDR REA,
 * Herdr-Rea, herdrrea. "rea"/"Rea" need a right boundary (no lowercase letter after them) so
 * upstream prose such as "Herdr reaches" or "Herdr reads" is not the old product name. Case is
 * spelled out per letter: never compile this with the "i" flag (it would undo the boundary).
 */
export const OLD_NAME = /[Hh][Ee][Rr][Dd][Rr][ _-]?(?:REA|[Rr]ea(?![a-z]))/g;
/** An inline keep mark must give its reason: `name-check: keep (<reason>)`. */
export const KEEP_MARK = /name-check: keep \([^)]+\)/;
const MAX_BYTES = 4 * 1024 * 1024;
const BINARY_EXT = new Set(["png", "ico", "icns", "jpg", "jpeg", "gif", "webp", "pdf", "woff", "woff2", "ttf", "otf", "zip", "gz", "xz", "tar", "deb", "msi", "exe", "dll", "so", "a", "wasm", "lock", "figcraft", "mp4", "webm", "ogg", "wav", "mp3"]);
// Comment leaders by extension, for "comment" lines (never failing without --strict).
const COMMENTS = {
  rs: ["//"], js: ["//", "/*", "*"], mjs: ["//", "/*", "*"], cjs: ["//", "/*", "*"], ts: ["//", "/*", "*"], tsx: ["//", "/*", "*"], jsx: ["//", "/*", "*"],
  css: ["/*", "*"], scss: ["/*", "*", "//"], c: ["//", "/*", "*"], h: ["//", "/*", "*"], cs: ["//", "/*", "*"], go: ["//", "/*", "*"], zig: ["//"],
  sh: ["#"], bash: ["#"], py: ["#"], toml: ["#"], yml: ["#"], yaml: ["#"], ps1: ["#", "<#"], psm1: ["#"], just: ["#"], dockerfile: ["#"], conf: ["#"], service: ["#"], desktop: ["#"], hbs: ["{{!"],
  html: ["<!--"], xml: ["<!--"], wxs: ["<!--"], wxl: ["<!--"], svg: ["<!--"], cmd: ["REM", "::"], bat: ["REM", "::"],
  dotenv: ["#"],
};

/** The extension used to pick comment leaders ("justfile", "Dockerfile" and ".env*" by name). */
export function kindOf(path) {
  const base = path.split("/").pop();
  if (/^justfile$/i.test(base)) return "just";
  if (/^Dockerfile/.test(base)) return "dockerfile";
  if (/^\.env/.test(base)) return "dotenv";
  const m = /\.([A-Za-z0-9]+)$/.exec(base);
  return m ? m[1].toLowerCase() : "";
}

/** True when the line, trimmed, starts with a comment leader of its file kind. */
export function isCommentLine(kind, line) {
  const t = line.trimStart();
  return (COMMENTS[kind] || []).some((lead) => t.startsWith(lead));
}

/** `**` any depth, `*` within one segment, `?` one character. */
export function globToRegExp(glob) {
  let re = "";
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === "*" && glob[i + 1] === "*") {
      i++;
      if (glob[i + 1] === "/") { i++; re += "(?:.*/)?"; } else re += ".*";
    } else if (c === "*") re += "[^/]*";
    else if (c === "?") re += "[^/]";
    else re += c.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${re}$`);
}

/** Validates and compiles the allow-list. Every entry needs a reason ("why"). */
export function compileAllow(raw) {
  const errors = [];
  const need = (e, where) => { if (!e || typeof e.why !== "string" || !e.why.trim()) errors.push(`${where}: every entry needs a "why"`); };
  const paths = (raw.paths || []).map((e, i) => { need(e, `paths[${i}]`); return { ...e, re: globToRegExp(e.glob) }; });
  const tokens = (raw.tokens || []).map((e, i) => {
    need(e, `tokens[${i}]`);
    if (!e.match && !e.re) errors.push(`tokens[${i}]: needs "match" or "re"`);
    let re;
    try { re = new RegExp(e.re ?? e.match.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), e.caseSensitive === false ? "gi" : "g"); } catch (err) { errors.push(`tokens[${i}]: ${err.message}`); }
    // A token whose text has no old name would allow nothing: a mistake in the list.
    if (e.match && !new RegExp(OLD_NAME.source).test(e.match)) errors.push(`tokens[${i}]: "${e.match}" holds no old name`);
    return { ...e, regex: re, files: (e.files || []).map(globToRegExp), notFiles: (e.notFiles || []).map(globToRegExp) };
  });
  const history = (raw.history || []).map((e, i) => { need(e, `history[${i}]`); return { ...e, fileRe: globToRegExp(e.file), from: new RegExp(e.from) }; });
  if (errors.length) throw new Error(`name-check allow-list: ${errors.join("; ")}`);
  return { paths, tokens, history };
}

/** The path entry allowing this whole file, if any. */
export function allowedPath(allow, path) {
  return allow.paths.find((p) => p.re.test(path)) || null;
}

/** True when a comment leader comes before `index` on the line (a trailing marker comment). */
function commentBefore(kind, line, index) {
  const head = line.slice(0, index);
  return (COMMENTS[kind] || ["//", "#", "/*", "<!--"]).some((lead) => head.includes(lead));
}

/**
 * Findings for one file's text: [{path, line, col, match, kind: "text"|"comment", text}].
 * `text` is for the terminal only: --json leaves it out (lines can hold personal paths).
 * Allowed occurrences are counted in `stats.allowed` instead.
 */
export function checkText(path, text, allow, stats = { allowed: 0, history: 0 }) {
  const kind = kindOf(path);
  const tokens = allow.tokens.filter((t) => (!t.files.length || t.files.some((f) => f.test(path))) && !t.notFiles.some((f) => f.test(path)));
  const hist = allow.history.find((h) => h.fileRe.test(path));
  const out = [];
  let inHistory = false;
  const lines = text.split(/\r?\n/);
  lines.forEach((line, n) => {
    if (hist && !inHistory && hist.from.test(line)) inHistory = true;
    OLD_NAME.lastIndex = 0;
    if (!OLD_NAME.test(line)) return;
    if (inHistory) { stats.history++; return; }
    if (KEEP_MARK.test(line)) { stats.allowed++; return; }
    // Spans covered by allowed tokens on this line.
    const covered = [];
    for (const t of tokens) {
      t.regex.lastIndex = 0;
      let m;
      while ((m = t.regex.exec(line))) {
        if (m[0].length === 0) { t.regex.lastIndex++; continue; }
        if (t.commentOnly && !commentBefore(kind, line, m.index)) continue;
        covered.push([m.index, m.index + m[0].length]);
      }
    }
    const comment = isCommentLine(kind, line);
    OLD_NAME.lastIndex = 0;
    let m;
    while ((m = OLD_NAME.exec(line))) {
      const [a, b] = [m.index, m.index + m[0].length];
      if (covered.some(([x, y]) => x <= a && b <= y)) { stats.allowed++; continue; }
      out.push({ path, line: n + 1, col: a + 1, match: m[0], kind: comment ? "comment" : "text", text: line.trim().slice(0, 160) });
    }
  });
  return out;
}

/** Tracked files (git ls-files) under root; a plain walk when root is not a git work tree. */
export function listFiles(root) {
  try {
    const out = execFileSync("git", ["-C", root, "ls-files", "-z", "--cached"], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, stdio: ["ignore", "pipe", "ignore"] });
    const top = execFileSync("git", ["-C", root, "rev-parse", "--show-toplevel"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    if (resolve(top) === resolve(root)) return out.split("\0").filter(Boolean);
  } catch { /* not a git tree: walk */ }
  const files = [];
  const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      if (e.name === ".git" || e.name === "node_modules" || e.name === "target") continue;
      const p = join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.isFile()) files.push(relative(root, p).split(sep).join("/"));
    }
  };
  walk(root);
  return files.sort();
}

/** Runs the check over a tree. Returns {summary, findings}. */
export function run({ root, allow, strict = false }) {
  const stats = { allowed: 0, history: 0 };
  const summary = { files_listed: 0, files_scanned: 0, files_skipped_path: 0, files_skipped_binary: 0, occurrences_allowed: 0, occurrences_history: 0, findings_text: 0, findings_comment: 0, failing: 0, by_area: {} };
  const findings = [];
  for (const path of listFiles(root)) {
    summary.files_listed++;
    if (allowedPath(allow, path)) { summary.files_skipped_path++; continue; }
    const ext = kindOf(path);
    const full = join(root, path);
    let buf;
    try {
      if (BINARY_EXT.has(ext) || statSync(full).size > MAX_BYTES) { summary.files_skipped_binary++; continue; }
      buf = readFileSync(full);
    } catch { continue; } // listed but deleted in the work tree
    if (buf.subarray(0, 8000).includes(0)) { summary.files_skipped_binary++; continue; }
    summary.files_scanned++;
    for (const f of checkText(path, buf.toString("utf8"), allow, stats)) {
      findings.push(f);
      summary[f.kind === "comment" ? "findings_comment" : "findings_text"]++;
      const area = path.includes("/") ? path.split("/")[0] + "/" : path;
      summary.by_area[area] = (summary.by_area[area] || 0) + 1;
    }
  }
  summary.occurrences_allowed = stats.allowed;
  summary.occurrences_history = stats.history;
  summary.failing = summary.findings_text + (strict ? summary.findings_comment : 0);
  return { summary, findings };
}

function main(argv) {
  const here = dirname(fileURLToPath(import.meta.url));
  const opt = { root: resolve(here, ".."), allow: null, strict: false, report: false, json: null, quiet: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--root") opt.root = resolve(argv[++i]);
    else if (a === "--allow") opt.allow = resolve(argv[++i]);
    else if (a === "--json") opt.json = resolve(argv[++i]);
    else if (a === "--strict") opt.strict = true;
    else if (a === "--report") opt.report = true;
    else if (a === "--quiet") opt.quiet = true;
    else { process.stderr.write(`name-check: unknown argument ${a}\n`); return 2; }
  }
  const allowFile = opt.allow ?? join(opt.root, "scripts/name-check.allow.json");
  let allow;
  try {
    allow = compileAllow(existsSync(allowFile) ? JSON.parse(readFileSync(allowFile, "utf8")) : {});
  } catch (e) {
    process.stderr.write(`${e.message}\n`);
    return 2;
  }
  const { summary, findings } = run({ root: opt.root, allow, strict: opt.strict });
  if (!opt.quiet) {
    for (const f of findings) {
      if (f.kind === "comment" && !opt.strict) continue;
      process.stdout.write(`${f.path}:${f.line}:${f.col}: ${f.kind}: ${f.match}: ${f.text}\n`);
    }
  }
  const failing = summary.failing;
  process.stdout.write(`name-check: ${summary.files_scanned} files scanned, ${summary.findings_text} text and ${summary.findings_comment} comment findings, ${summary.occurrences_allowed} allowed, ${summary.occurrences_history} in history; ${failing ? `FAIL (${failing})` : "PASS"}${opt.report ? " (report only)" : ""}\n`);
  // Without the line text: a JSON file becomes evidence or a CI artifact, and lines can hold paths.
  if (opt.json) writeFileSync(opt.json, JSON.stringify({ summary, findings: findings.map(({ text: _text, ...f }) => f) }, null, 2) + "\n");
  return opt.report ? 0 : failing ? 1 : 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
