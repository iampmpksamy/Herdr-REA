#!/usr/bin/env python3
"""S19 security review: findings.json and review.json from the review round's outputs.
Reads <scratchpad>/s19rv/{findings.before-review.json,run/...}; writes
<repo>/docs/evidence/m08/s19/security/{findings.json,review.json} (review.json: appends a round)."""
import json, os, re

HOME = os.path.expanduser("~")
REPO = f"{HOME}/herdr-rea-linux/app"
SCR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RV = f"{SCR}/s19rv/run"
EV = f"{REPO}/docs/evidence/m08/s19/security"
RAWREL = "docs/evidence/m08/s19/security/raw"

steps = {}
for line in open(f"{RV}/steps.jsonl"):
    d = json.loads(line)
    steps[d["name"]] = d

def results(f):
    p = f"{RV}/out/{f}"
    if not os.path.exists(p):
        return None
    return json.load(open(p))

def counts(f):
    d = results(f)
    if d is None:
        return None
    c = {}
    for r in d.get("results", []):
        c[r["result"]] = c.get(r["result"], 0) + 1
    return c

def check(f, sub):
    d = results(f) or {}
    return [r for r in d.get("results", []) if sub in r["check"]]

def stepi(name):
    s = steps.get(name, {})
    return {"step": name, "start": s.get("start"), "end": s.get("end"), "rc": s.get("rc"), "log": f"{RAWREL}/review/logs/{s.get('log')}" if s else None}

def pwcounts(f):
    d = results(f)
    if d is None:
        return None
    c = {}
    def walk(s):
        for sp in s.get("specs", []):
            for t in sp.get("tests", []):
                st = t["results"][-1]["status"] if t.get("results") else "none"
                c[st] = c.get(st, 0) + 1
        for x in s.get("suites", []):
            walk(x)
    for s in d.get("suites", []):
        walk(s)
    return c

def logtail(name, pat):
    s = steps.get(name)
    if not s:
        return None
    t = open(f"{RV}/logs/{s['log']}", errors="replace").read()
    m = [l for l in t.splitlines() if re.search(pat, l)]
    return m[-1] if m else None

sec = {"counts": counts("m08-security.json"), **stepi("rv-m08-security"), "file": f"{RAWREL}/review/out/m08-security.json"}
conn = []
for i in range(1, 6):
    hj = check(f"m08-connector-{i}.json", "4409 hijack")
    conn.append({"run": i, "counts": counts(f"m08-connector-{i}.json"), **stepi(f"rv-m08-connector-{i}"), "file": f"{RAWREL}/review/out/m08-connector-{i}.json",
                 "hijack_check": hj[0]["result"] if hj else "NOT FOUND", "hijack_detail": hj[0]["detail"] if hj else None})
pw = {"counts": pwcounts("playwright-chrome.json"), **stepi("rv-playwright"), "file": f"{RAWREL}/review/out/playwright-chrome.json", "specs": "m08-security m08-sync m08-inbox (Chrome, one worker)"}
hist = {"before_lines": open(f"{RV}/out/histlines-before.txt").read().strip() if os.path.exists(f"{RV}/out/histlines-before.txt") else None,
        "after_lines": open(f"{RV}/out/histlines-after.txt").read().strip() if os.path.exists(f"{RV}/out/histlines-after.txt") else None}
def snap(n):
    p = f"{RV}/out/snap-{n}.json"
    return json.load(open(p)) if os.path.exists(p) else None
sb, sa = snap("before"), snap("after")
hist["snapshot_shell_history_equal"] = bool(sb and sa and sb.get("shell_history") == sa.get("shell_history"))
hist["snapshots_equal"] = bool(sb and sa and sb == sa)
hist["person_core_strict_equal"] = bool(sb and sa and all(sb[k] == sa[k] for k in ("strict", "person_core_runtime", "person_core_state")))
nh = {**stepi("rv-neutral-history"), "result": logtail("rv-neutral-history", r"control \(")}
all_conn_pass = all(c["hijack_check"] == "PASS" for c in conn)
running_true = sum('"running":true' in (c["hijack_detail"] or "") for c in conn)

review_round = {
    "label": "newly executed (S19 review round, after the review findings were fixed)",
    "run_as": "RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0 HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 2700 <scratchpad>/s19rv/run/rv.sh (copy: " + RAWREL + "/review/scripts/rv.sh)",
    "first_step_start": min(s["start"] for s in steps.values()), "last_step_end": max(s["end"] for s in steps.values()),
    "builds": {**stepi("rv-builds"), "note": "no-op builds (gateway and connector up to date); connector/target/debug is the default build (test-adapter marker count 0)"},
    "m08_security": sec, "m08_connector_runs": conn, "playwright": pw, "neutral_shell_history_check": nh, "host": hist,
}

F = json.load(open(f"{SCR}/s19rv/findings.before-review.json"))
F["label"] = "newly executed (dev runs, the official run and its follow-up, the review round); CI facts read with gh are marked as cited"
for t in F["test_fixes"]:
    if t["id"] == "S19-SEC-3":
        t["what"] = ("gateway/tests/m08-connector.mjs '4409 hijack' asserted ensure-running's running=true. It now asserts started=true, and (S19 review) its detail names every condition: "
                     "started, the identity_conflict state, B keeps its own core id, A online, plus ensure-running's whole answer. The other conditions are unchanged.")
        raced = [c["run"] for c in conn if '{"started":true,"state":true,"coreB":true,"onlineA":true}' in (c["hijack_detail"] or "") and '"running":false' in (c["hijack_detail"] or "")]
        t["race_reproduced"] = (f"review run {raced}: ensure-running answered running=false while started, the identity_conflict state, B's own core id and A online were all true; "
                                "the pre-S19 check would have failed there with exactly the official run's detail. So the race is real; that it caused the official failure is the likely explanation, still an inference."
                                if raced else "not reproduced in the review round")
        t["cause"] = ("NOT CONFIRMED for the official run itself (its detail did not name the failed condition). Suspected: the hijacking daemon lives about 50 ms (connector-b.log of a diagnostic rerun: started ...15884, 4409 at ...15932, stopped ...15936) and "
                      "ensure-running polls every 50 ms (connector/src/cli.rs: 40 polls, then running = running(home).is_some()), so running=false is possible. Code reading is consistent "
                      "with it: gateway/src/link.rs closes an Identity::Conflict hello 4409 before the registry or A's link is touched, so B's core id and A's route should not change. "
                      "The review round then showed the race itself (see race_reproduced), which makes it the likely cause; it remains an inference for the official run.")
        t["official_run"] = ("m08-connector 53/1 (2026-11-28T13:26:42-13:28:03+05:30): this check failed; its whole detail was 'identity_conflict {\"code\":\"identity_conflict\",\"message\":\"another connection "
                             "or machine claims this identity\"}' (copy: " + RAWREL + "/official/out/m08-connector.json); which condition failed was not printed")
        t["diagnosis"] = ("two reruns of a temporary copy that printed every condition (dev4-conn-1 13:45:56-13:47:15, dev4-conn-2 13:47:15-13:48:35+05:30): 54/0 each, both with running=true, "
                          "so the failure was not reproduced (copies: " + RAWREL + "/dev/out/dev4-conn-{1,2}.json); the temporary copy was deleted")
        t["follow_up"] = "m08-connector.mjs with started=true: 54/0 (step followup-m08-connector, 2026-11-28T13:49:11-13:50:31+05:30), " + RAWREL + "/official/out/followup-m08-connector.json"
        t["review_round"] = (f"m08-connector.mjs with every condition printed, 5 runs ({conn[0]['start']} - {conn[-1]['end']}): " +
                             ", ".join(f"run {c['run']} {c['counts']}" for c in conn) +
                             f"; the 4409 check {'PASS in all 5' if all_conn_pass else 'did not pass in every run'}; ensure-running reported running=true in {running_true} of 5")
        t["row_status"] = ("TM-08: PASS with a flaky history (tm-results.json): the check passed in the follow-up and in all 5 review runs; the official run's failure is attributed to the reproduced race by inference"
                           if all_conn_pass else "TM-08: see tm-results.json (a review run failed)")
F["test_fixes"] += [
    {"id": "S19-SEC-5", "row": "TM-02", "what": "gateway/tests/m08-security.mjs's static check missed path-qualified ServerCertVerifier impls (`impl rustls::client::danger::ServerCertVerifier for X`) and DangerousClientConfig (\\w* cannot match ::). The pattern now also matches `impl ... ServerCertVerifier` with any path, DangerousClientConfig and danger:: paths, and the check first runs it on 8 bypass forms (all must match) and 2 safe lines (none may match). connector/src is clean, as before.",
     "review_round": f"m08-security {sec['counts']} ({sec['start']} - {sec['end']})"},
    {"id": "S19-SEC-6", "row": "TM-13", "what": "gateway/tests/m08-security.mjs sent Origin null, another port and no Origin only to /api/v2/events, and accepted any non-101 (a connection error or a timeout too) for the missing Origin. Now all four refused forms (https://evil.example, null, another port of the Hub's address, none) go to /api/v2/events, /api/v2/attach and /api/v1/attach, and each must be exactly 403 (12 probes); the header claims only that.",
     "review_round": f"m08-security {sec['counts']}: " + "; ".join(f"{r['result']} {r['detail'][:200]}" for r in check("m08-security.json", "TM-13: Origin"))},
    {"id": "S19-SEC-7", "row": "TM-30", "what": "gateway/tests/m08-security.mjs's TM-30 record ignored its own predicate (OBSERVED whenever `hc send` typed). It is now OBSERVED only when the web client still holds control and the lease's epoch and holder are unchanged, else FAIL.",
     "review_round": "; ".join(f"{r['result']} {r['detail'][:200]}" for r in check("m08-security.json", "TM-30"))},
]
F["host_safety_incidents"] = [{
    "id": "S19-SEC-4",
    "severity": "medium (host safety: the person's own file)",
    "what": ("The sandbox Hub's core terminals ran scripts/m08/neutral-shell.sh (bash --norc --noprofile, interactive) with the person's HOME, because scripts/m08-sandbox.sh hub-start does not "
             "set HOME. An interactive bash saves its history to ~/.bash_history when it exits and trims the file to HISTFILESIZE (500 without an rc file). The Playwright specs therefore "
             "appended what they typed in Hub terminals to the person's ~/.bash_history. The m08-sandbox.sh snapshot did not cover that file, so 'snapshots equal' could not see it."),
    "seen": ("found by the review, checked read-only by counting test-marker lines only (no other content printed): the S19 spec web/e2e/m08-security.spec.ts added 12 lines (4 per run: "
             "dev3 13:09 and 13:10, and the official run's web-playwright step, 13:34:11-13:36:09; the file's mtime is 13:36:08); older lines from m08-sync.spec.ts and m08-inbox.spec.ts "
             "(echo BROWSER_..., echo PID_$$, ./fake-agent.sh) are there too. The file has exactly 500 lines, so older lines of the person's own history may have been cut. Nothing was "
             "removed or edited by this review: the person decides about clean-up."),
    "fix": ("scripts/m08/neutral-shell.sh exports HISTFILE= (empty: bash then saves no history; unset is not enough, bash sets the default again). scripts/m08-sandbox.sh snapshot now "
            "records ~/.bash_history's size and mtime (never its content) under shell_history, so a later run's before/after comparison shows such a write."),
    "verified": (f"newly executed in the review round: {nh.get('result')} ({nh['start']} - {nh['end']}, rc {nh['rc']}); the Playwright run of m08-security, m08-sync and m08-inbox "
                 f"({pw['start']} - {pw['end']}, {pw['counts']}) on a Hub with the fixed shell; ~/.bash_history lines before {hist['before_lines']} and after {hist['after_lines']}, "
                 f"snapshot shell_history equal: {hist['snapshot_shell_history_equal']}"),
    "not_done": ("hub-start still keeps the person's HOME, and suites that start the Hub without SHELL=neutral-shell.sh (gateway/tests/m08-connector.mjs, m08-sync.mjs, m08-pairing.mjs, "
                 "connector/tests/gateway_pairing.mjs, scripts/m08/s8-workspace-e2e.mjs, s10-control-e2e.mjs, scripts/ecosystem-gui.mjs) give the Hub core the person's SHELL too: "
                 "a terminal they open on the Hub's own core reads the person's shell files. Giving hub-start a throwaway HOME (the review's stronger suggestion) changes every suite's "
                 "Hub (git identity, ssh lookups) and needs every suite re-run: left to the lead."),
}]
hs = F["host_safety"]
hs["snapshots"] = ("scripts/m08-sandbox.sh snapshot before and after every job: equal in each job (A, B, C, the follow-up, every dev job); job A's 'before' equals job C's 'after'. "
                   "S19 review: that snapshot did not cover ~/.bash_history, which the Playwright jobs (dev3 twice, job B) did change: see host_safety_incidents S19-SEC-4. "
                   f"Review round: snapshots (now with ~/.bash_history size and mtime) equal: {hist['snapshots_equal']}; the person's core sockets and state equal: {hist['person_core_strict_equal']}.")
hs["shell_history"] = ("S19-SEC-4: test lines were appended to the person's ~/.bash_history by the Playwright runs before the review (12 from the S19 spec, more from older specs) and the file "
                       "may have been cut to 500 lines; nothing was cleaned up (the person decides).")
F["open_issues"] = [x for x in F["open_issues"] if not x.startswith("Rows still open")] + [
    "Rows still open by design or by decision (tm-results.json 'open' and 'gaps'): AR-1..AR-4 sign-offs; TM-19 Windows Files cases (open item 27(a)); TM-25 Hub-owned missing agent (open item 23); TM-18 ssh_config StrictHostKeyChecking and the v1 add route (open items 26(c), 26(f)); TM-26/29 live-tile steps (open items 6, 8); S19 review: TM-31 (the Playwright shared-input banner check is not written), TM-23 (the count-equality form and a two-browser race are not tested), TM-24 (not run on Windows).",
    "S19-SEC-4 follow-ups for the lead: tell the person about ~/.bash_history (test lines appended, possibly cut to 500 lines); consider a throwaway HOME for hub-start and the neutral shell for every suite's Hub.",
    "TM-08: the official run's failure of the 4409 check is attributed by inference to the ensure-running race that review run 4 showed (S19-SEC-3); the check now prints every condition, so a repeat failure will say which one.",
]
F["review"] = "docs/evidence/m08/s19/security/review.json (the S19 security review findings and what was done for each)"
txt = json.dumps(F, indent=1, ensure_ascii=False).replace(REPO, "<repo>").replace(HOME, "~")
open(f"{EV}/findings.json", "w").write(txt + "\n")
json.dump(review_round, open(f"{SCR}/s19rv/review_round.json", "w"), indent=1)
print(json.dumps(review_round, indent=1)[:4000])
