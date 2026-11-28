#!/usr/bin/env python3
"""S19 security review: append this round's outcomes to <repo>/docs/evidence/m08/s19/security/review.json.
Reads <scratchpad>/s19rv/review_round.json (written by update_findings.py) and the new tm-results.json."""
import json, os

HOME = os.path.expanduser("~")
REPO = f"{HOME}/herdr-rea-linux/app"
SCR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EV = f"{REPO}/docs/evidence/m08/s19/security"
RAWREL = "docs/evidence/m08/s19/security/raw"
rr = json.load(open(f"{SCR}/s19rv/review_round.json"))
tm = json.load(open(f"{EV}/tm-results.json"))
summ = tm["summary"]
sec, conn, pw, nh, host = rr["m08_security"], rr["m08_connector_runs"], rr["playwright"], rr["neutral_shell_history_check"], rr["host"]
conn_txt = "; ".join(f"run {c['run']} {c['start']}-{c['end'][11:]} {c['counts']} 4409 check {c['hijack_check']}" for c in conn)
sec_txt = f"gateway/tests/m08-security.mjs {sec['start']}-{sec['end'][11:]} rc {sec['rc']}: {sec['counts']} ({sec['file']})"
pw_txt = f"Playwright Chrome {pw['specs']} {pw['start']}-{pw['end'][11:]} rc {pw['rc']}: {pw['counts']} ({pw['file']})"
VER = "verified by reading the cited files and outputs, 2026-11-28T14:00-14:08+05:30"

findings = [
 {"n": 1, "severity": "medium", "file": "gateway/tests/m08-connector.mjs", "line": 500,
  "issue": "TM-08 reported 'PASS after a test fix' on an unconfirmed cause; the record printed only stB.state.",
  "verification": "CONFIRMED: the official m08-connector.json FAIL detail is only 'identity_conflict {...}'; dev4-conn-1/2 show running=true (no reproduction); the committed detail still printed only stB.",
  "outcome": "fixed",
  "fix": "the 4409 check's detail now names every condition ({started,state,coreB,onlineA} plus ensure-running's code/running/started/error, state, error, coreB, Aonline); the code comment calls the cause a hypothesis; findings.json S19-SEC-3 says the cause is not confirmed for the official run, and records that review run 4 showed the suspected race (running=false, every other condition true); tm-results.json computes TM-08 from the runs: " + summ["TM-08"],
  "rerun": "newly executed: " + conn_txt},
 {"n": 2, "severity": "medium", "file": "docs/evidence/m08/s19/security/tm-results.json", "line": 60,
  "issue": "rows PASS despite their own open notes (TM-31, TM-23, TM-24); needs vs row_status contradict (TM-14, TM-28); SKIPPED counted as executed.",
  "verification": "CONFIRMED: make_results.py set row_status from a hand-set category; needs came from a regex on the notes; pw() returned SKIPPED as newly_executed and outside 'bad'.",
  "outcome": "fixed",
  "fix": "make_results.py: every note is classified (windows, person, owner sign-off, not written, not tested, cited, open item = gaps; 'outside target' names a limit outside the row's ECOSYSTEM-SECURITY.md target and says why; 'note' = information, and a note whose text says not written/tested/run counts as a gap); row_status is computed (FAIL, INCOMPLETE, ACCEPTED RISK, PARTIAL when any gap, PASS); SKIPPED and PARTLY SKIPPED are not executed and block PASS. TM-23 " + summ["TM-23"].split(" (")[0] + ", TM-24 " + summ["TM-24"].split(" (")[0] + ", TM-31 " + summ["TM-31"].split(" (")[0] + ". TM-14 and TM-28 stay PASS: their notes are outside the row's target (the Hub ships for Linux only and its Windows unit step is non-gating; the live tile is a deployment step, the target is the unit and e2e lockout tests), now classified 'outside target', so needs is empty.",
  "rerun": "make_results.py regenerated tm-results.json and runs.json (no test run needed); status changes: " + json.dumps(tm.get("status_changes_in_review"))},
 {"n": 3, "severity": "medium", "file": "docs/evidence/m08/s19/security/runs.json", "line": 5,
  "issue": "raw outputs (the official m08-connector FAIL, Playwright JSONs, cargo logs, scripts) only in the session scratchpad.",
  "verification": "CONFIRMED: the evidence folder held 5 files; tm-results 'steps' named scratchpad files; runs.json named <scratchpad> scripts.",
  "outcome": "fixed",
  "fix": f"copied, redacted (scratchpad, repo and home paths, user and host names, 43/86-character key-like strings, cookie and bearer values) into {RAWREL}/official (out, logs, steps.jsonl, tree.txt, scripts), {RAWREL}/dev (the dev runs findings.json cites) and {RAWREL}/review; scanned with the same patterns (PEM keys, key-like base64url, cookie, bearer, CSRF, setup-token and seed values, personal paths, user and host names, the scratchpad path): 0 hits; tm-results 'steps'/'file' and runs.json now point at these repository paths; the failing record's detail is also embedded in tm-results.json (official_detail) and findings.json.",
  "rerun": "copy_raw.py official/review + scan (not a test)"},
 {"n": 4, "severity": "low", "file": "gateway/tests/m08-security.mjs", "line": 484,
  "issue": "TM-13 null/missing/other-port Origins only on /api/v2/events; eventsNone !== 101 accepted -1/-2.",
  "verification": "CONFIRMED: only eventsNull/None/Port probes; the attach routes got only https://evil.example; gateway/src/api.rs origin_ok refuses a missing Origin on all three routes, so exactly 403 is the right expectation.",
  "outcome": "fixed",
  "fix": "four refused forms x three routes (12 probes), each === 403; the header claims only that.",
  "rerun": "newly executed: " + sec_txt},
 {"n": 5, "severity": "low", "file": "gateway/tests/m08-security.mjs", "line": 535,
  "issue": "TM-30 record ignored its own predicate.",
  "verification": "CONFIRMED: the explicit result was localTyped ? OBSERVED : FAIL.",
  "outcome": "fixed",
  "fix": "OBSERVED only when typed, the web client still in control, lease epoch present and unchanged, holder unchanged.",
  "rerun": "newly executed: " + sec_txt},
 {"n": 6, "severity": "low", "file": "docs/evidence/m08/s19/security/runs.json", "line": 13,
  "issue": "tree note said only m08-connector.mjs changed after the official start; ECOSYSTEM-SECURITY.md changed too.",
  "verification": "CONFIRMED: ECOSYSTEM-SECURITY.md mtime 13:12:07 > start 13:11:24; git diff excluding both files gives the recorded 6515f582...9191, excluding only m08-connector.mjs gives b9ce5719... (checked 2026-11-28T14:05+05:30, before the review changed more files).",
  "outcome": "fixed",
  "fix": "the note in tm-results.json and runs.json names both files (the test change, re-run in the follow-up; documentation only) and the command that reproduces the hash; a separate review_tree records the review round's tree.",
  "rerun": "none needed (documentation)"},
 {"n": 7, "severity": "medium", "file": "scripts/m08/neutral-shell.sh", "line": 5,
  "issue": "Playwright Hub shells wrote test commands into the person's ~/.bash_history; the snapshot does not cover it; the host-safety claim missed it.",
  "verification": "CONFIRMED read-only (line counts of test markers only, no content printed): OSC52-SENT, TITLES-SENT, S19LINK, S19JS 3 lines each at lines 451-458 and 493-496; fake-agent.sh 15, 'echo PID_' 10, 'echo BROWSER_' 10; the file has exactly 500 lines, mtime 13:36:08; m08-sandbox.sh hub-start sets no HOME; an interactive bash --norc --noprofile wrote ~/.bash_history in a throwaway HOME, with HISTFILE= it did not (also checked: unset HISTFILE before a new bash does not help).",
  "outcome": "fixed (partly: see not_done)",
  "fix": "neutral-shell.sh exports HISTFILE=; m08-sandbox.sh snapshot records ~/.bash_history size and mtime (shell_history); findings.json host_safety corrected and incident S19-SEC-4 added; the person is to be told (lead); nothing in ~/.bash_history was cleaned or edited.",
  "not_done": "hub-start still keeps the person's HOME (the stronger suggestion): it changes every suite's Hub (git identity, ssh lookups) and needs every suite re-run; suites starting the Hub without the neutral shell give its core the person's SHELL too. Left to the lead (findings.json open_issues).",
  "rerun": f"newly executed: {nh.get('result')} ({nh['start']}-{nh['end'][11:]}, rc {nh['rc']}); {pw_txt}; ~/.bash_history lines before {host['before_lines']} after {host['after_lines']}; snapshot shell_history equal {host['snapshot_shell_history_equal']}; whole snapshots equal {host['snapshots_equal']}"},
 {"n": 8, "severity": "medium", "file": "docs/evidence/m08/s19/security/tm-results.json", "line": 4027,
  "issue": "TM-31 PASS although its target evidence (the shared-input header with desktop_lease_support=false) does not exist.",
  "verification": "CONFIRMED (same defect as finding 2 for TM-31).",
  "outcome": "fixed",
  "fix": "TM-31 is " + summ["TM-31"] + "; the Playwright banner check was not written in this round (open).",
  "rerun": "make_results.py regenerated tm-results.json"},
 {"n": 9, "severity": "low", "file": "gateway/tests/m08-connector.mjs", "line": 500,
  "issue": "same as finding 1 (hypothesis-based change; the detail prints only stB).",
  "verification": "CONFIRMED (duplicate of finding 1).",
  "outcome": "fixed (with finding 1)",
  "fix": "see finding 1; findings.json and tm-results.json label the cause as an inference.",
  "rerun": "see finding 1"},
 {"n": 10, "severity": "low", "file": "gateway/tests/m08-security.mjs", "line": 328,
  "issue": "the TM-02 pattern missed path-qualified ServerCertVerifier impls and DangerousClientConfig.",
  "verification": "CONFIRMED with node: false for 'impl rustls::client::danger::ServerCertVerifier for Skip {' and 'impl danger::ServerCertVerifier for Skip {', true only for the plain form; no DangerousClientConfig pattern; connector/src has no hit (35 files).",
  "outcome": "fixed",
  "fix": "pattern /\\bimpl\\b[^{;]*\\bServerCertVerifier\\b|DangerousClientConfig|\\bdanger::|\\.dangerous\\(|danger_accept|NoCertificateVerification|accept_invalid/, self-tested in the check on 8 bypass forms (all caught) and 2 safe lines (none caught); connector/src: 0 hits.",
  "rerun": "newly executed: " + sec_txt},
]
doc = json.load(open(f"{EV}/review.json")) if os.path.exists(f"{EV}/review.json") else {"slice": "S19", "part": "security pass (gate 28): review rounds", "rounds": []}
doc["rounds"].append({
  "round": len(doc["rounds"]) + 1, "label": "newly executed where a rerun is named; nothing committed",
  "review_round_run": {k: rr[k] for k in ("run_as", "first_step_start", "last_step_end")},
  "findings": findings,
  "files_changed": ["gateway/tests/m08-connector.mjs", "gateway/tests/m08-security.mjs", "scripts/m08/neutral-shell.sh", "scripts/m08-sandbox.sh",
                    "docs/evidence/m08/s19/security/{tm-results.json,runs.json,findings.json,review.json}", f"{RAWREL}/ (new)"],
  "statuses_after": {k: v.split(" (")[0] for k, v in summ.items()},
})
txt = json.dumps(doc, indent=1, ensure_ascii=False).replace(REPO, "<repo>").replace(HOME, "~")
open(f"{EV}/review.json", "w").write(txt + "\n")
print("review.json rounds:", len(doc["rounds"]))
