// HERDR REA M09 (S1): tests of the old-name check. `node --test scripts/name-check.test.mjs`
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { OLD_NAME, checkText, compileAllow, globToRegExp, isCommentLine, kindOf, allowedPath } from "./name-check.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const script = join(here, "name-check.mjs");
const realAllow = compileAllow(JSON.parse(readFileSync(join(here, "name-check.allow.json"), "utf8")));
const old = (s) => (s.match(new RegExp(OLD_NAME.source, OLD_NAME.flags)) || []);
const failing = (path, text, allow = realAllow) => checkText(path, text, allow).filter((f) => f.kind === "text");

test("every spelling of the 0.8.0 name is found, and nothing else", () => {
  for (const s of ["Herdr REA", "herdr-rea", "herdr_rea", "HerdrREA", "Herdr-REA", "HERDR REA", "herdr rea", "Herdr-Rea", "herdrrea", "herdr_rea_connector", "HerdrREAConnector", "herdr-rea.", "(herdr-rea)"]) assert.equal(old(s).length, 1, s);
  // Upstream Herdr prose is not the old product name (review S1: a right boundary after "rea").
  for (const s of ["OpTermix", "herdr-app", "herdr-core", "herdr", "REA_HUB_NAME", "rea-protocol", "rea.control", "Herdr", "Herdr reaches it over ssh", "official Herdr reads that folder", "Herdr really", "herdr-reader", "Herdr Realm"]) assert.equal(old(s).length, 0, s);
  assert.equal(old("herdr-rea-connector and Herdr REA").length, 2);
});

test("globs: ** any depth, * one segment", () => {
  assert.ok(globToRegExp("docs/evidence/**").test("docs/evidence/m08/a/b.json"));
  assert.ok(globToRegExp("**/tests/**").test("connector/tests/x.rs"));
  assert.ok(globToRegExp("**/tests/**").test("tests/x.rs"));
  assert.ok(!globToRegExp("**/tests/**").test("src/testsx/y.rs"));
  assert.ok(globToRegExp("docs/MILESTONE-0?-*.md").test("docs/MILESTONE-08-RELEASE.md"));
  assert.ok(!globToRegExp("docs/MILESTONE-0?-*.md").test("docs/MILESTONE-10-PLAN.md"));
  assert.ok(!globToRegExp("scripts/*.mjs").test("scripts/ci/a.mjs"));
});

test("comment lines are told apart per file kind", () => {
  assert.equal(kindOf("justfile"), "just");
  assert.equal(kindOf("deployment/self-host/Dockerfile"), "dockerfile");
  assert.ok(isCommentLine("rs", "    // Herdr REA: x"));
  assert.ok(isCommentLine("rs", "/// docs"));
  assert.ok(isCommentLine("sh", "  # x"));
  assert.ok(!isCommentLine("md", "# Herdr REA heading"), "a Markdown heading is text");
  assert.ok(!isCommentLine("rs", 'let s = "Herdr REA"; // x'));
});

test("visible text fails; comments are reported but do not fail", () => {
  const allow = compileAllow({});
  const f = checkText("src/main.rs", 'println!("Herdr REA");\n// Herdr REA here\n', allow);
  assert.deepEqual(f.map((x) => [x.line, x.col, x.kind, x.match]), [[1, 11, "text", "Herdr REA"], [2, 4, "comment", "Herdr REA"]]);
});

test("an inline keep mark allows the whole line, only with a reason", () => {
  const f = checkText("src/rea.rs", 'pub const LEGACY_HOME_FOLDER: &str = "herdr-rea"; // name-check: keep (0.8.0 home)\n', compileAllow({}));
  assert.equal(f.length, 0);
  for (const bare of ['assert_eq!(x, "herdr-rea"); // name-check: keep', 'assert_eq!(x, "herdr-rea"); // name-check: keep ()', 'assert_eq!(x, "herdr-rea"); // name-check: keep S4']) {
    assert.equal(checkText("src/rea.rs", bare, compileAllow({})).length, 1, bare);
  }
});

test("dotenv files: '#' lines are comments", () => {
  assert.equal(kindOf("deployment/self-host/.env.example"), "dotenv");
  assert.equal(kindOf(".env"), "dotenv");
  const f = checkText("deployment/self-host/.env.example", "# Kept herdr-rea project name.\nREA_HUB_NAME=Herdr REA Hub\n", compileAllow({}));
  assert.deepEqual(f.map((x) => [x.line, x.kind]), [[1, "comment"], [2, "text"]]);
});

test("a token allows only the occurrences it covers", () => {
  const allow = compileAllow({ tokens: [{ match: "herdr-rea-web", why: "core session" }] });
  assert.equal(failing("x.sh", "HC_SESSION=herdr-rea-web", allow).length, 0);
  // The same line also naming the product still fails for the product name (a trailing comment
  // on a code line counts as text: only whole comment lines are "comment").
  const f = failing("x.sh", "HC_SESSION=herdr-rea-web # Herdr REA Hub", allow);
  assert.deepEqual(f.map((x) => x.match), ["Herdr REA"]);
  assert.equal(failing("x.md", "session herdr-rea-web of the Herdr REA Hub", allow).length, 1);
  // A token never covers a longer, different name.
  assert.equal(failing("x.md", "image herdr-rea-gateway", allow).length, 1);
});

test("tokens can be limited to files or kept out of files", () => {
  const allow = compileAllow({ tokens: [{ match: "herdr-rea-connector", files: ["connector/src/keystore/**"], why: "keyring" }, { match: "herdr-rea-web", notFiles: ["web/package.json"], why: "session" }] });
  assert.equal(failing("connector/src/keystore/secret_service.rs", 'const APPLICATION: &str = "herdr-rea-connector";', allow).length, 0);
  assert.equal(failing("connector/src/autostart.rs", '"herdr-rea-connector".into()', allow).length, 1);
  assert.equal(failing("web/package.json", '"name": "herdr-rea-web",', allow).length, 1);
  assert.equal(failing("docs/HUB.md", "session `herdr-rea-web`", allow).length, 0);
});

test("upstream-sync markers are allowed only as comments, in the exact spelling", () => {
  assert.equal(failing("src/a.rs", "    foo(); // HERDR REA M08: why").length, 0);
  assert.equal(failing("defaults/frame/x.html", "<!-- HERDR REA M05 --><p>Hello</p>").length, 0);
  assert.equal(failing("web/src/index.html", "<h1>HERDR REA</h1>").length, 1, "uppercase visible text is still the old name");
  assert.equal(failing("src/a.rs", 'let s = "Herdr Rea"; // HERDR REA M08').length, 1);
});

test("CHANGELOG: released entries are history, the new entry is checked", () => {
  const text = "# Changelog\n\n## [0.9.0] - 2026-12-01\n- Herdr REA is now OpTermix.\n\n## [0.8.0] - 2026-11-28\n- Connect to your Herdr REA Hub.\n";
  const f = failing("CHANGELOG.md", text);
  assert.deepEqual(f.map((x) => x.line), [4]);
});

test("the reviewed allow-list keeps the owner's compat ids and flags renamed names", () => {
  const casa = "deployment/casaos/docker-compose.yml";
  assert.equal(failing(casa, "name: herdr-rea").length, 0, "CasaOS app id");
  assert.equal(failing(casa, "  store_app_id: herdr-rea").length, 0, "CasaOS store id");
  assert.equal(failing(casa, "    container_name: herdr-rea-gateway").length, 0, "container name");
  assert.equal(failing(casa, "        source: /DATA/AppData/herdr-rea/data").length, 0, "data folders");
  assert.equal(failing(casa, "      REA_GW_CORE_SESSION: herdr-rea-web").length, 0, "Hub core session");
  assert.equal(failing(casa, "    image: herdr-rea-gateway:0.8.0-uid1000").length, 1, "the image is renamed (S7)");
  assert.equal(failing(casa, "      REA_HUB_NAME: Herdr REA Hub").length, 1, "the Hub name becomes OpTermix Hub (S7)");
  assert.equal(failing(casa, "    en_us: Herdr REA").length, 1, "the tile title");
  assert.equal(failing("connector/src/keystore/secret_service.rs", 'const APPLICATION: &str = "herdr-rea-connector";').length, 0, "keyring application");
  assert.equal(failing("connector/src/keystore/mod.rs", '            _ => "Herdr REA device key",').length, 1, "the keyring label is renamed (S5)");
  assert.equal(failing("protocol/rea-protocol/src/hc.rs", 'pub const RESERVED_SESSIONS: [&str; 3] = ["default", "herdr-rea", "herdr-rea-web"];').length, 0, "reserved sessions");
  assert.equal(failing("docs/LINUX-INSTALLATION.md", "Run `HC_SESSION=herdr-rea hc ls`.").length, 0, "the desktop core session");
  assert.equal(failing("docs/LINUX-INSTALLATION.md", "Settings live in ~/.config/herdr-rea.").length, 1, "the old home in current docs");
  assert.equal(failing("README.md", "https://github.com/iampmpksamy/Herdr-REA/releases").length, 1, "the repository URL (M8)");
  assert.equal(failing("web/package.json", '  "name": "herdr-rea-web",').length, 1, "the npm package is renamed (S6)");
  for (const p of ["vendor/herdr-core/README.md", "docs/evidence/m08/s1/result.json", "docs/MILESTONE-08-RELEASE.md", "docs/MILESTONE-09-PLAN.md", "connector/tests/cli.rs", "scripts/m08-sandbox.sh", "scripts/palette.test.ts"]) {
    assert.ok(allowedPath(realAllow, p), p);
  }
  for (const p of ["README.md", "docs/MIGRATION-GUIDE.md", "src/main.rs", "web/src/index.html", "deployment/casaos/docker-compose.yml", "scripts/package-linux.py", "docs/MILESTONE-10-PLAN.md"]) {
    assert.ok(!allowedPath(realAllow, p), p);
  }
});

test("an allow-list entry without a reason, or a token without an old name, is refused", () => {
  assert.throws(() => compileAllow({ paths: [{ glob: "docs/**" }] }), /needs a "why"/);
  assert.throws(() => compileAllow({ tokens: [{ match: "optermix", why: "x" }] }), /holds no old name/);
  assert.throws(() => compileAllow({ tokens: [{ why: "x" }] }), /needs "match" or "re"/);
});

test("the command line: exit codes, report mode, JSON and a bad allow-list", () => {
  const root = mkdtempSync(join(tmpdir(), "rea-m09-namecheck-"));
  const outFile = `${root}.out.json`; // outside the scanned tree
  try {
    mkdirSync(join(root, "scripts"));
    mkdirSync(join(root, "docs/evidence"), { recursive: true });
    writeFileSync(join(root, "scripts/name-check.allow.json"), JSON.stringify({ paths: [{ glob: "docs/evidence/**", why: "records" }] }));
    writeFileSync(join(root, "docs/evidence/old.md"), "Herdr REA 0.8.0 run\n");
    writeFileSync(join(root, "README.md"), "# OpTermix\n");
    writeFileSync(join(root, "logo.png"), Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 0, 0x48, 0x65]));
    const runCheck = (...args) => spawnSync(process.execPath, [script, "--root", root, ...args], { encoding: "utf8" });

    let r = runCheck();
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /PASS/);

    writeFileSync(join(root, "README.md"), "# OpTermix\n\nFormerly Herdr REA.\n");
    r = runCheck();
    assert.equal(r.status, 1);
    assert.match(r.stdout, /^README\.md:3:10: text: Herdr REA: Formerly Herdr REA\.$/m);

    r = runCheck("--report", "--quiet", "--json", outFile);
    assert.equal(r.status, 0);
    assert.doesNotMatch(r.stdout, /README\.md:3/);
    const out = JSON.parse(readFileSync(outFile, "utf8"));
    assert.equal(out.summary.findings_text, 1);
    assert.equal(out.summary.files_skipped_path, 1);
    assert.equal(out.findings[0].path, "README.md");
    assert.equal(out.findings[0].text, undefined, "--json never stores the line text");

    writeFileSync(join(root, "README.md"), "# OpTermix\n");
    writeFileSync(join(root, "a.sh"), "# Herdr REA leftover comment\n");
    assert.equal(runCheck().status, 0, "comments pass by default");
    assert.equal(runCheck("--strict").status, 1, "and fail with --strict");

    writeFileSync(join(root, "scripts/name-check.allow.json"), JSON.stringify({ paths: [{ glob: "x/**" }] }));
    r = runCheck();
    assert.equal(r.status, 2);
    assert.match(r.stderr, /needs a "why"/);
    assert.equal(runCheck("--bogus").status, 2);
  } finally {
    rmSync(root, { recursive: true, force: true });
    rmSync(outFile, { force: true });
  }
});
