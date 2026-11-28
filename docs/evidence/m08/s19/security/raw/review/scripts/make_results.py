#!/usr/bin/env python3
"""S19 security pass: per-row results (TM-01..TM-31) from the official run's logs and JSON outputs,
and (S19 review) from the review round run after the review findings were fixed.

Reads <scratchpad>/s19sec/run/{steps.jsonl,logs,out,tree.txt} and <scratchpad>/s19rv/run/{...};
writes <repo>/docs/evidence/m08/s19/security/tm-results.json and runs.json. Every test entry says
whether it was newly executed (with its step, start/end, rc and the repository copy of its raw
output under docs/evidence/m08/s19/security/raw/) or cited (with its source).
S19 review: a row's status is computed from its tests and its classified notes (never set by hand);
a Playwright test that was skipped counts as not executed and blocks PASS."""
import json, os, re, sys, glob

RUN = os.path.dirname(os.path.abspath(__file__)) + "/run"
REPO = os.path.expanduser("~/herdr-rea-linux/app")
OUTDIR = os.environ.get("MR_OUTDIR") or f"{REPO}/docs/evidence/m08/s19/security"
HOME = os.path.expanduser("~")

steps = {}
for line in open(f"{RUN}/steps.jsonl"):
    d = json.loads(line)
    steps[d["name"]] = d  # the last run of a name wins (none repeat in the official run)

ANSI = re.compile(r"\x1b\[[0-9;]*m")

def log(name):
    p = f"{RUN}/logs/{steps[name]['log']}" if name in steps else None
    return ANSI.sub("", open(p, errors="replace").read()) if p and os.path.exists(p) else ""

# ---- cargo logs: (step, target, name, status) ----
CRATE_STEPS = {
    "protocol": ["protocol-test"],
    "connector": ["connector-test", "connector-test-adapters", "sandbox_core", "tls_hub", "keystore"],
    "gateway": ["gateway-test"],
}
cargo = []
cargo_totals = {}
for crate, names in CRATE_STEPS.items():
    for st in names:
        target = None
        p = f = i = 0
        for l in log(st).splitlines():
            m = re.match(r"\s+Running (?:unittests )?(\S+)", l)
            if m:
                target = m.group(1)
                continue
            m = re.match(r"test (\S+) \.\.\. (ok|FAILED|ignored)", l)
            if m:
                cargo.append((st, target, m.group(1), m.group(2)))
            m = re.match(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", l)
            if m:
                p += int(m.group(1)); f += int(m.group(2)); i += int(m.group(3))
        cargo_totals[st] = {"passed": p, "failed": f, "ignored": i}

def rust(crate, ident):
    """ident: 'tests/x.rs::fn' (integration) or 'module::tests::fn' (unit, any src target)."""
    hits = []
    for st, target, name, status in cargo:
        if st not in CRATE_STEPS[crate]:
            continue
        if ident.startswith("tests/"):
            t, fn = ident.split("::", 1)
            if target == t and name == fn:
                hits.append((st, status))
        elif name == ident or name.endswith("::" + ident):
            if target and target.startswith("src/"):
                hits.append((st, status))
    ran = [h for h in hits if h[1] != "ignored"]
    if not hits:
        return "NOT FOUND", []
    if not ran:
        return "IGNORED", [h[0] for h in hits]
    return ("FAIL" if any(s == "FAILED" for _, s in ran) else "PASS"), sorted({h[0] for h in ran})

# ---- node suites (JSON outputs) ----
def suite_json(name, base=None):
    p = f"{base or RUN + '/out'}/{name}"
    if not os.path.exists(p):
        return None
    d = json.load(open(p))
    return d

def suite_results(name, base=None):
    d = suite_json(name, base)
    if d is None:
        return None
    if isinstance(d, dict):
        r = d.get("results") or []
    else:
        r = d
    out = []
    for x in r:
        if isinstance(x, dict):
            out.append((x.get("check") or x.get("name") or x.get("step") or "", x.get("result") or x.get("status") or ""))
    return out

def suite_details(name, sub, base=None):
    d = suite_json(name, base)
    r = (d.get("results") or []) if isinstance(d, dict) else (d or [])
    return [x.get("detail", "") for x in r if isinstance(x, dict) and sub in (x.get("check") or "")]

def suite(name, sub, base=None):
    rs = suite_results(name, base)
    if rs is None:
        return "NOT RUN", []
    hits = [(c, r) for c, r in rs if sub in c]
    if not hits:
        return "NOT FOUND", []
    res = [r for _, r in hits]
    if any(r == "FAIL" for r in res):
        return "FAIL", [c for c, _ in hits]
    if all(r in ("PASS", "OBSERVED", "INFO", "KNOWN", "SKIP", "PENDING") for r in res):
        if all(r == "OBSERVED" for r in res):
            return "OBSERVED", [c for c, _ in hits]
        if all(r in ("INFO", "SKIP", "PENDING", "KNOWN") for r in res):
            return "/".join(sorted(set(res))), [c for c, _ in hits]
        return "PASS", [c for c, _ in hits]
    return "UNKNOWN " + ",".join(res), [c for c, _ in hits]

# ---- Playwright ----
def pw_tests(name, base=None):
    d = suite_json(name, base)
    if d is None:
        return None
    out = []
    def walk(s, prefix):
        for sp in s.get("specs", []):
            for t in sp.get("tests", []):
                st = t["results"][-1]["status"] if t.get("results") else "none"
                out.append((s.get("file", prefix) + " > " + sp["title"], st, t.get("projectName")))
        for c in s.get("suites", []):
            walk(c, prefix)
    for s in d.get("suites", []):
        walk(s, s.get("file", ""))
    return out

def pw(name, sub, base=None):
    """S19 review: a skipped test is not executed: SKIPPED (all) or PARTLY SKIPPED (some) block PASS."""
    ts = pw_tests(name, base)
    if ts is None:
        return "NOT RUN", []
    hits = [t for t in ts if sub in t[0]]
    if not hits:
        return "NOT FOUND", []
    st = {h[1] for h in hits}
    names = [h[0] for h in hits]
    if st & {"failed", "timedOut", "interrupted"}:
        return "FAIL", names
    if st == {"skipped"}:
        return "SKIPPED", names
    if "skipped" in st:
        return "PARTLY SKIPPED", names
    if st == {"passed"}:
        return "PASS", names
    return "UNKNOWN " + ",".join(sorted(st)), names

def step_ok(name):
    if name not in steps:
        return "NOT RUN", []
    return ("PASS" if steps[name]["rc"] == 0 else "FAIL"), [name]

# ---- the rows ----
def R(c, i): return ("rust", c, i)
def S(n, sub): return ("suite", n, sub)
def P(n, sub): return ("pw", n, sub)
def T(n, what): return ("step", n, what)
def C(what, src): return ("cited", what, src)

CI_CONN = "ci-connector run 46117738375 on f6b4de8: success (both jobs; read with gh run list/run view, 2026-11-28T13:00:48+05:30); Windows job 140895218704 log: connector windows.rs 13 passed 1 ignored, impostor_hub 12, malicious_hub 18, rotation 3 (read with gh run view --log, 13:00:54+05:30)"
CI_LINUX = "ci-linux run 46117738364 on f6b4de8: success (gh, 2026-11-28T13:00:48+05:30)"
CI_WIN = "ci-windows run 46117738352 on f6b4de8: success (gh, 2026-11-28T13:00:48+05:30; allow-lists 5 known upstream desktop failures)"
CI_WEB = "ci-web run 46117738327 on f6b4de8: success (gh, 2026-11-28T13:00:48+05:30)"
SEC = "m08-security.json"

ROWS = [
 ("TM-01", "Device impersonation: forged device_id, stolen device.json, replayed handshake", [
   S("m08-connector.json", "an impostor key for A's device id"), S("m08-connector.json", "a valid proof replayed on another socket"),
   S("m08-connector.json", "a stale proof (ts 125 s old)"), S("m08-connector.json", "pre-auth timeout"),
   S("m08-connector.json", "re-authentication after revocation is refused"),
   S(SEC, "TM-01: raw proofs with B's real key for another hub_id"),
   R("gateway", "link::tests::proofs_are_checked_against_this_socket_and_the_device_row"),
   R("gateway", "devices::tests::signature_checks_refuse_other_keys_tampering_revoked_and_expired"),
   R("protocol", "auth::tests::typed_handshake_helpers_check_formats_identity_and_binding"), R("protocol", "auth::tests::signed_strings_are_exact"),
   R("protocol", "auth::tests::sign_and_verify_reject_tampering_other_keys_and_bad_encodings"),
   R("connector", "tests/keystore.rs::a_copied_device_json_cannot_authenticate"), R("connector", "tests/keystore.rs::secret_service_slots_round_trip_per_home"),
   S("gateway-pairing.json", "the device key is in the 0600 file store"),
   C("connector/tests/windows.rs::credential_manager_round_trip (Windows Credential Manager)", CI_CONN)],
  "PARTIAL_ON_HOST", ["windows: Credential Manager runs only on the GitHub-hosted Windows runner (cited CI), not on a person's Windows PC",
                      "not separately testable: the 60 s hub_nonce lifetime (the 10 s pre-auth timeout closes first); the file-store opt-in badge (UI) has no test"]),
 ("TM-02", "Rogue Hub impostor (DNS hijack, mis-issued certificate) not relaying to the real Hub", [
   R("connector", "tests/impostor_hub.rs::a_hub_with_another_key_gets_nothing"), R("connector", "tests/impostor_hub.rs::a_challenge_for_another_hub_or_stale_is_refused"),
   R("connector", "tests/impostor_hub.rs::a_welcome_not_bound_to_our_nonce_is_refused"), R("connector", "tests/impostor_hub.rs::a_4403_before_the_welcome_keeps_the_keys_and_device_json"),
   R("connector", "tests/impostor_hub.rs::a_signed_revocation_before_the_welcome_deletes_an_unsigned_one_does_not"), R("connector", "tests/impostor_hub.rs::an_unproven_4401_never_deletes_next"),
   R("connector", "tests/tls_hub.rs::the_hub_certificate_is_verified_with_the_ca_file_and_refused_without_it"),
   R("connector", "tls::tests::a_missing_or_empty_ca_file_is_refused"), R("connector", "tls::tests::handshake_failures_carry_their_code"),
   R("connector", "tests/malicious_hub.rs::requests_before_hello_ack_run_nothing"), R("protocol", "tests/auth_vectors.rs::a_welcome_bound_to_another_nonce_is_rejected"),
   S("gateway-pairing.json", "pairing.json pins the Hub key"), S("m08-connector.json", "auth.challenge verifies with the Hub key"),
   S(SEC, "TM-02: static: the connector never skips certificate verification"),
   C("connector/tests/impostor_hub.rs on Windows (12 passed)", CI_CONN)],
  "PASS_ON_HOST", ["not testable offline: the platform verifier against a public CA (no network, no public certificate here)"]),
 ("TM-03", "Active relay at the TLS terminator injects frames after a genuine handshake", [
   R("connector", "tests/malicious_hub.rs::forbidden_ops_addresses_argv_and_paths_never_reach_the_core"), R("connector", "tests/malicious_hub.rs::the_kill_switch_disconnects_within_2s_and_clears_leases")],
  "ACCEPTED_RISK", ["AR-1 (owner sign-off: not signed, docs/ECOSYSTEM-SECURITY.md): no control exists to test; only the blast-radius controls run here (TM-09, TM-11); person: the AR-1 sign-off and the choice of LAN/private URL or Cloudflare Access"]),
 ("TM-04", "Pairing code brute force, request replay or spam", [
   S("m08-pairing.json", "a reused code gives 404"), S("m08-pairing.json", "five wrong codes close the window"), S("m08-pairing.json", "an identical replayed request gives 409 nonce_seen"),
   S("m08-pairing.json", "a poll signed by another key gives 401"), S("m08-pairing.json", "a replayed poll gives 409 replayed"), S("m08-pairing.json", "a request 121 s old gives 401 stale_timestamp"),
   S("m08-pairing.json", "an expired window: the right code gives 404"), S("m08-pairing.json", "an expired request: the device's poll gives 410 expired"),
   S("m08-pairing.json", "a burst from one address: the sixth request in 10 minutes gives 429"), S("m08-pairing.json", "overall, the eleventh request in an hour gives 429"),
   S("m08-pairing.json", "connectors on but no window open: pairing requests are 404"), S("m08-pairing.json", "once its device is revoked, the claimed request answers 410 claimed"),
   R("gateway", "pairing::tests::wrong_codes_close_the_window_after_five"), R("gateway", "pairing::tests::replays_bad_signatures_and_stale_clocks_are_refused"),
   R("gateway", "pairing::tests::an_injected_clock_expires_windows_and_requests"), R("gateway", "pairing::tests::bursts_are_rate_limited_per_address_and_overall"),
   R("gateway", "pairing::tests::the_happy_path_creates_one_device_and_machine_and_claims_once"), R("protocol", "ids::tests::pairing_codes_normalize_and_hash"),
   R("protocol", "tests/auth_vectors.rs::random_ids_and_codes_have_the_contract_formats")],
  "PASS_ON_HOST", []),
 ("TM-05", "Pairing phishing: the owner approves an attacker's request", [
   S("m08-pairing.json", "approve without the fingerprint tick gives 422"), S("m08-pairing.json", "approve without step-up gives 403 reauth_required"),
   S("m08-pairing.json", "opening a pairing window without step-up gives 403 reauth_required"), S("m08-pairing.json", "a second approval in the same window is refused"),
   S("m08-pairing.json", "the other request of that window is told: 410 denied"), S("m08-pairing.json", "the owner's page lists the request"),
   R("gateway", "pairing::tests::one_device_per_window_and_a_core_id_belongs_to_its_first_device"), P("playwright-chrome.json", "pair a computer: window, code, fingerprint, step-up, approve, revoke"),
   S("gateway-pairing.json", "pairing.json removed; the default policy written"), R("connector", "policy::tests::a_missing_policy_denies_everything"),
   S(SEC, "TM-12: all 10 step-up routes"),
   C("desktop GUI: the fingerprint in four groups equal to the Hub's pending request", "docs/evidence/m08/s15/gui-run.json (2026-11-26T12:30:44Z-12:38:51Z)")],
  "PARTIAL_ON_HOST", ["the desktop's fingerprint display is cited from the S15 GUI run, not re-run here",
                      "AR-4 (the owner approves without comparing fingerprints; owner sign-off not signed): a human step",
                   "note: 'new devices start default-deny' holds partly: the pairing default policy has remote access, view and layout_edit on"]),
 ("TM-06", "A compromised credential that never rotates or expires", [
   R("connector", "tests/rotation.rs::rotation_promotes_the_new_key_only_after_the_ack"), R("connector", "tests/rotation.rs::after_a_crash_between_steps_next_is_tried_first_then_current"),
   R("connector", "tests/rotation.rs::a_lost_ack_is_recovered_without_losing_the_hubs_key"),
   R("gateway", "devices::tests::rotation_keeps_the_old_key_for_a_day_and_needs_both_signatures"),
   S("m08-connector.json", "rotate: device.rotate, rotate.ack, the key promoted"), S("m08-connector.json", "after rotation the connector authenticates with the new key"),
   S("m08-connector.json", "the key before the rotation no longer authenticates"), R("connector", "tests/impostor_hub.rs::an_expired_credential_stops_at_once"),
   S("m08-pairing.json", "signed poll after approval: 200 approved with device, machine, scopes and a 90-day expiry"),
   S("m08-pairing.json", "a device whose credential expired (never revoked)"),
   S(SEC, "TM-06: an expired credential (never revoked)"),
   C("connector/tests/rotation.rs on Windows (3 passed)", CI_CONN)],
  "PASS_ON_HOST", []),
 ("TM-07", "Revocation fails to cut access, or cuts it by killing work", [
   S("m08-connector.json", "revocation cuts the link within 1 s"), S("m08-connector.json", "revocation leaves the terminal running"),
   S("m08-connector.json", "after the revoke the marker keeps counting"), S("m08-connector.json", "the revocation is audited (device_revoked)"),
   S("m08-connector.json", "the connector deletes its credential"), S("m08-connector.json", "a socket authenticated before the revoke and saying hello after it"),
   S("m08-connector.json", "the revoked machine is not held for the new core id"),
   R("connector", "tests/impostor_hub.rs::revocation_detaches_clears_leases_and_deletes_the_keys"), R("gateway", "machines::tests::revoked_machines_are_never_held_or_rebound"),
   R("gateway", "link::tests::revoked_machines_are_not_bound_and_a_held_replacement_unbinds_the_old_core"),
   S("harness.json", "revocation"), P("playwright-chrome.json", "pair a computer: window, code, fingerprint, step-up, approve, revoke"),
   C("scripts/ci/connector-harness.mjs revocation checks on the GitHub-hosted Windows runner", CI_CONN)],
  "PASS_ON_HOST", ["not tested: cancelling an op in flight at the revoke (no dedicated check)"]),
 ("TM-08", "Unauthorized machine registration or core-id hijack", [
   S("m08-connector.json", "4409 hijack"), S("m08-connector.json", "the hijack is audited"), S("m08-connector.json", "after the hijack attempt A keeps its route"),
   S("m08-connector.json", "a wiped core (new core id) is held"), S("m08-connector.json", "rebind to a core id the machine does not wait for"), S("m08-connector.json", "POST /rebind (step-up) binds the new core"),
   R("gateway", "link::tests::identity_is_the_machine_core_another_machine_or_new"), R("gateway", "machines::tests::a_held_connector_machine_is_rebound_only_to_the_core_it_waits_for"),
   R("gateway", "machines::tests::rebind_check_refuses_before_anything_changes"), R("gateway", "machines::tests::a_core_in_another_machines_history_comes_back_only_for_review"),
   R("gateway", "import::tests::sightings_are_classified_by_core_id_then_host_name_never_by_alias"), R("gateway", "import::tests::an_add_never_takes_over_another_machines_name"),
   S("m08-machines.json", "same host name with another core is only `possible`"), S("m08-machines.json", "a wiped core behind the alias")],
  "PASS_ON_HOST", []),
 ("TM-09", "The Hub becomes a remote-execution relay (raw RPC, x/t3, on, argv/env injection)", [
   R("connector", "tests/malicious_hub.rs::forbidden_ops_addresses_argv_and_paths_never_reach_the_core"), R("connector", "tests/malicious_hub.rs::requests_before_hello_ack_run_nothing"),
   R("connector", "tests/malicious_hub.rs::online_hello_and_snapshot_are_sanitized_and_local_only"), R("connector", "tests/malicious_hub.rs::events_are_local_sanitized_stamped_coalesced_and_docs_debounced"),
   R("connector", "tests/malicious_hub.rs::registry_pushes_are_sanitized_and_status_json_holds_no_secrets"), R("connector", "core_link::tests::the_gate_refuses_everything_the_connector_never_sends"),
   R("connector", "core_link::tests::sessions_are_explicit_and_never_default"), R("connector", "daemon::tests::the_inbox_takes_known_commands_only"),
   R("protocol", "wire_connector::tests::ops_are_an_allow_list"), R("protocol", "wire_connector::tests::terminal_start_validates_agents_tasks_cwd_and_place"),
   R("protocol", "wire_connector::tests::events_from_other_machines_and_other_docs_are_dropped"), R("protocol", "ids::tests::terminal_addresses_are_canonical_tn_only"),
   R("protocol", "tests/fixtures.rs::malicious_fixtures_are_refused"), R("gateway", "attach_v2::tests::no_route_reaches_send_keys_or_interrupt"),
   R("connector", "tests/sandbox_core.rs::connect_snapshot_events_edit_and_kill_switch_on_the_real_core"),
   C("connector/tests/malicious_hub.rs on Windows (18 passed)", CI_CONN)],
  "PASS_ON_HOST", []),
 ("TM-10", "Cross-device or cross-machine authorization", [
   S("m08-pairing.json", "device credentials are refused on client APIs"), S("m08-pairing.json", "the device-credential attempts changed nothing"),
   S("m08-pairing.json", "a Bearer header next to the cookie"), R("gateway", "api::tests::device_credentials_are_recognised_and_proxy_basic_auth_is_not"),
   R("gateway", "api_v2::tests::bearer_is_refused_on_v2_only"), S("m08-connector.json", "A goes online: mutual authentication"),
   S("m08-connector.json", "v2 auto on a machine whose policy has control off"), R("connector", "tests/malicious_hub.rs::capabilities_are_checked_against_the_local_policy"),
   R("gateway", "corewatch::tests::a_connector_core_without_layout_edit_is_read_only"), R("gateway", "workspace_ops::tests::read_only_states_change_the_etag_and_a_refusal_is_not_served_from_the_cache"),
   R("gateway", "endpoint::tests::held_machines_are_not_routed"), S("m08-files.json", "files and git off (the pairing default)"),
   S(SEC, "TM-10: a device signature on /api/v2/machines"), S(SEC, "TM-10: with layout_edit off"),
   R("connector", "tests/impostor_hub.rs::a_welcome_for_another_machine_is_refused")],
  "PASS_ON_HOST", []),
 ("TM-11", "A compromised Hub (database or process)", [
   R("connector", "tests/malicious_hub.rs::the_kill_switch_disconnects_within_2s_and_clears_leases"), R("connector", "tests/malicious_hub.rs::the_kill_switch_works_while_the_hub_stops_reading"),
   R("connector", "tests/malicious_hub.rs::the_kill_switch_acts_during_the_handshake"), R("connector", "tests/sandbox_core.rs::connect_snapshot_events_edit_and_kill_switch_on_the_real_core"),
   R("connector", "tests/files.rs::the_app_home_is_never_read_or_written_and_git_settings_never_written"), R("connector", "tests/files.rs::reads_never_reach_the_app_home_through_a_second_path"),
   R("connector", "tests/files.rs::the_app_home_without_a_dot_is_never_read_or_written"), R("connector", "tests/files.rs::git_is_never_offered_for_a_folder_holding_the_app_home"),
   R("connector", "tests/files.rs::files_that_git_settings_include_and_startup_files_are_never_written"), R("connector", "tests/narrowing.rs::the_narrowing_holds_end_to_end"),
   R("connector", "tests/person_home.rs::shared_folders_never_plant_what_git_or_a_login_shell_runs"),
   R("connector", "policy::tests::shared_folders_around_the_app_home_and_the_home_folder_are_refused_or_warned_about"),
   R("connector", "audit::tests::hub_supplied_fields_are_checked_and_noisy_kinds_cannot_flood"), R("connector", "tests/prefs.rs::a_refusal_carrying_a_value_the_desktop_refuses_is_never_listed_or_written"),
   S("m08-files.json", "TM-11/TM-19: a shared folder holding the desktop's app home"),
   S(SEC, "TM-11: remote_access=false written on desktop A"), S(SEC, "TM-11: wiping the Hub's database leaves the desktop's audit.jsonl untouched"),
   C("connector/tests/windows.rs::startup_profiles_and_app_data_are_never_written (Windows)", CI_CONN)],
  "PARTIAL_ON_HOST", ["AR-3 (a compromised Hub has owner-level control within each desktop's enabled capabilities; owner sign-off not signed)",
                      "residual open item 27(h): programs a repository's config names at non-dot work-tree paths are replaceable when Files and Git are both on (not fixed here)",
                      "windows: files.rs, narrowing.rs and person_home.rs are Linux-only; Windows runs only windows.rs (cited CI)"]),
 ("TM-12", "Browser session theft", [
   S("m08-sync.json", "TM-12: revoking a session closes its rea-sync.v1 and rea-terminal.v2 sockets"),
   R("gateway", "ws::tests::the_re_check_needs_the_origin_and_the_same_session"), R("gateway", "ws::tests::the_re_check_does_not_refresh_the_idle_clock"),
   R("gateway", "auth::tests::sessions_expire_revoke_and_store_no_token"), R("gateway", "auth::tests::step_up_needs_the_password_lasts_ten_minutes_and_counts_failures"),
   R("gateway", "auth::tests::password_change_checks_the_old_one_and_ends_other_sessions"), R("gateway", "api::tests::cookies_are_found_by_exact_name"),
   S("m07-e2e.json", "HttpOnly"), S("m08-pairing.json", "settings change without step-up gives 403 reauth_required"),
   S("m08-pairing.json", "device rename needs step-up and compares rev"), S("m08-pairing.json", "owner revoke needs step-up"),
   R("gateway", "workspace_ops::tests::ending_terminals_from_a_phone_needs_a_step_up"),
   S(SEC, "TM-12: the session cookie is __Host-rea_session"), S(SEC, "TM-12: the database holds the session token's SHA-256 only"),
   S(SEC, "TM-12: all 10 step-up routes"), S(SEC, "TM-12: step-up with a wrong password"), S(SEC, "TM-12: a revoked session's cookie is refused"),
   T("web-unit", "web/src/app/core/sync.spec.ts and terminal-socket.spec.ts (the whole web unit suite)")],
  "PASS_ON_HOST", []),
 ("TM-13", "Cross-site WebSocket hijacking or Origin bypass", [
   S("m08-sync.json", "rea-sync.v1 refuses another Origin and a missing session"), S("m08-sync.json", "v2 refuses a name instead of the canonical tN, and another Origin"),
   S("m08-connector.json", "the device route refuses a Cookie (403) and an Origin (403)"), S("m08-pairing.json", "the connector route with a cookie gives 403"),
   S("m08-pairing.json", "a browser cookie on a device route gives 403 cookie_refused"), S("m08-pairing.json", "a browser Origin on a device route gives 403 origin_refused"),
   R("gateway", "link::tests::the_upgrade_is_gated_before_anything_is_read"), R("gateway", "ws::tests::the_re_check_needs_the_origin_and_the_same_session"),
   S(SEC, "TM-13: Origin https://evil.example"), S(SEC, "TM-13: the device route /api/v2/connector")],
  "PASS_ON_HOST", []),
 ("TM-14", "CSRF on new v2 mutations", [
   R("gateway", "api_v2::tests::every_declared_mutation_refuses_a_cookie_without_csrf"), S("m08-pairing.json", "every v2 owner mutation without x-csrf-token gives 403 bad_csrf"),
   S("m08-pairing.json", "every v2 owner mutation from another Origin gives 403 bad_origin"), S("m08-sync.json", "registry: PATCH is CAS on rev"),
   S("m08-sync.json", "lease route: a stale issued_at is 409 expired; no CSRF is 403"), S("m08-files.json", "a stale issued_at (409 expired) and a request without the CSRF token (403) commit nothing")],
  "PASS_ON_HOST", ["the Windows runner's non-gating Hub unit-test step failed this router test on f6b4de8 (CRLF checkout); fixed in api_v2.rs here, not yet run on Windows"]),
 ("TM-15", "XSS and malicious metadata from a compromised core", [
   R("protocol", "sanitize::tests::strips_c0_c1_del_and_bidi_and_keeps_markup_as_text"), R("protocol", "sanitize::tests::strips_invisible_format_separator_tag_and_filler_characters"),
   R("protocol", "sanitize::tests::caps_in_characters_not_bytes"), R("protocol", "sanitize::tests::strings_in_cleans_a_whole_tree"),
   R("protocol", "labels::tests::only_allow_listed_labels_leave_a_machine_and_values_are_sanitized"), R("protocol", "wire_connector::tests::the_hub_sanitizes_what_a_connector_sends"),
   R("protocol", "wire_connector::tests::hello_names_are_capped_and_checked"), R("protocol", "wire_connector::tests::registry_pushes_are_sanitized_before_the_desktop_sees_them"),
   R("protocol", "tests/fixtures.rs::malicious_fixtures_are_refused"), R("connector", "tests/malicious_hub.rs::online_hello_and_snapshot_are_sanitized_and_local_only"),
   R("gateway", "devices::tests::rename_is_compare_and_set_and_refuses_control_characters"), R("gateway", "machines::tests::machine_list_lines_need_an_alias_and_a_core_id"),
   S(SEC, "TM-15: a hostile title (OSC 2"), S(SEC, "TM-15: the same with a 10 KB title"), S(SEC, "TM-15: static: the web app has no raw-HTML sink"),
   P("playwright-chrome.json", "TM-15: a hostile core names a space and a tab"),
   T("web-unit", "web/src/app/core/terms.spec.ts displayText (TM-15) (the whole web unit suite)")],
  "PASS_ON_HOST", ["the browser check runs in Chromium only (Firefox and WebKit skip it; ci-web skips the hostile-core part: it needs a sandbox Hub)",
                   "the core itself kept no title from a 10 KB OSC string (recorded INFO); the cap was shown with a 700-character title"]),
 ("TM-16", "Terminal escape-sequence abuse (OSC 52 clipboard, OSC 8 link spoofing, title injection)", [
   P("playwright-chrome.json", "TM-16: OSC 52, OSC 8 and OSC 0/2 from a terminal program"), S(SEC, "TM-16: static: no xterm clipboard addon")],
  "PASS_ON_HOST", ["Chromium only (Playwright grants clipboard permissions there); not run in Firefox or WebKit"]),
 ("TM-17", "Malicious or oversized herdr-app corrupting a desktop's layout", [
   R("protocol", "tests/fixtures.rs::malicious_fixtures_are_refused"), R("protocol", "tests/fixtures.rs::a_2_mib_herdr_app_is_refused_before_parsing"),
   R("protocol", "tests/fixtures.rs::the_10000_deep_document_is_refused_and_never_overflows"), R("protocol", "tests/fixtures.rs::herdr_app_fixtures_are_valid_documents"),
   R("protocol", "herdr_app::tests::limits_on_depth_nodes_and_size"), R("protocol", "herdr_app::tests::unknown_types_content_and_ids_are_rejected"),
   R("protocol", "tests/desktop_contract.rs::every_fixture_decodes_as_the_desktop_document_and_keeps_its_unknown_fields"), R("protocol", "tests/desktop_contract.rs::whatever_validates_the_desktop_decodes"),
   R("protocol", "tests/edits.rs::a_document_that_does_not_validate_is_never_rewritten"),
   S("s8-e2e.json", "a document with an unknown node type"), S("s8-e2e.json", "put back: editable again"),
   T("web-unit", "web/src/app/core/workspace-doc.spec.ts (the whole web unit suite)"),
   C("src/mirror.rs::tests::every_protocol_fixture_decodes_and_keeps_unknown_fields (desktop; ci-linux scripts/test-linux.sh, ci-windows cargo test --bins)", CI_LINUX + "; " + CI_WIN)],
  "PARTIAL_ON_HOST", ["the desktop crate's own decode test is cited from ci-linux and ci-windows on the same HEAD (src/ is frozen; its test binary was not compiled here: a full desktop debug build)"]),
 ("TM-18", "SSH host-key spoofing for Hub-SSH machines", [
   S("m08-machines.json", "host-key preview: the key the machine shows"), S("m08-machines.json", "TM-18: adding without a confirmed fingerprint"),
   S("m08-machines.json", "another fingerprint than the machine shows is 409 fingerprint_mismatch"), S("m08-machines.json", "adding with the confirmed fingerprint"),
   S("m08-machines.json", "after the fixture's host key rotates the machine goes unreachable"), S("m08-machines.json", "nothing reconnects silently"),
   S("m08-machines.json", "adding with the new key confirmed is refused (409 host_key_changed)"), S("m08-machines.json", "an add that fails after its key was confirmed and appended"),
   R("gateway", "hostkey::tests::the_key_shown_and_confirmed_is_the_one_ssh_uses"), R("gateway", "hostkey::tests::an_appended_line_is_taken_back_exactly"),
   R("gateway", "hostkey::tests::known_hosts_lines_are_appended_with_private_modes"), R("gateway", "import::tests::a_failed_add_takes_back_the_key_it_trusted"),
   R("protocol", "wire_sync::tests::import_and_add_bodies_take_only_a_fingerprint_as_confirmation"), P("playwright-machines.json", "add an SSH machine"),
   C("gateway/tests/ssh-e2e.mjs 'unknown host key refused', 'changed host key refused' (M07 /api/v1)", "M07 evidence; not re-run: it needs two sshd fixture containers at once (rea-m06-a and rea-m06-c), the brief allows one")],
  "PARTIAL_ON_HOST", ["open item 26(c): the image's ssh_config has no explicit StrictHostKeyChecking yes (OpenSSH's default holds; not changed here)",
                      "open item 26(f), lead decision: POST /api/v1/machines and DELETE /api/v1/machines/{name} still need no confirmed fingerprint or step-up"]),
 ("TM-19", "Escaping file confinement on desktops", [
   R("connector", "tests/files.rs::traversal_absolute_paths_streams_and_device_names_are_refused"), R("connector", "tests/files.rs::links_are_followed_only_inside_and_never_written_through"),
   R("connector", "tests/files.rs::a_folder_swapped_for_a_link_mid_race_never_lets_an_op_out"), R("connector", "tests/files.rs::a_root_inside_a_larger_repository_never_uses_it"),
   R("connector", "tests/files.rs::no_write_reaches_a_git_directory_through_a_link_or_a_bare_layout"), R("connector", "tests/files.rs::no_client_can_build_a_repository_without_a_dot_git_name"),
   R("connector", "tests/files.rs::no_duplicate_or_move_ever_makes_a_git_directory"), R("connector", "tests/files.rs::a_copy_is_built_out_of_reach_and_never_left_half_made"),
   R("connector", "tests/files.rs::the_rename_fallback_never_loses_a_file"), R("connector", "tests/files.rs::files_that_git_settings_include_and_startup_files_are_never_written"),
   R("connector", "tests/files.rs::a_trash_op_never_removes_a_file_put_under_its_info_name"), R("connector", "tests/files.rs::trash_folders_are_never_written_by_a_client"),
   R("connector", "tests/narrowing.rs::the_narrowing_holds_end_to_end"),
   R("connector", "tests/person_home.rs::shared_folders_never_plant_what_git_or_a_login_shell_runs"),
   R("protocol", "paths::tests::writes_never_name_a_dot_component_or_a_short_name"), R("protocol", "paths::tests::device_names"),
   R("gateway", "files_v2::tests::protected_writes_never_leave_the_hub_and_git_write_is_its_own_switch"),
   R("gateway", "workspace::tests::the_guard_keeps_changes_out_of_dot_folders_and_dotfile_link_targets"), R("gateway", "workspace::tests::the_guard_never_overwrites_under_racing_changes"),
   R("gateway", "workspace::tests::the_git_wrapper_never_runs_anything_in_a_submodule"), R("gateway", "workspace::tests::files_changes_run_one_at_a_time_per_machine"),
   R("gateway", "api::tests::v1_git_writes_are_off_by_default_and_dotfile_changes_are_protected"),
   S("m08-files.json", "TM-19: preview inside; a link out"), S("m08-files.json", "S14 narrowing, desktop: dotfiles"), S("m08-files.json", "TM-19: no write names .git on the desktop"),
   S("m08-files.json", "Hub-SSH (S14 narrowing): dotfiles"), P("playwright-chrome.json", "m08-files"),
   T("eco-unit", "scripts/ecosystem.test.ts"), T("bun-mods", "scripts/changes.test.ts and files.test.ts"), T("web-unit", "web/src/app/core/files.spec.ts, ui/panels.spec.ts (the whole web unit suite)"),
   C("connector/tests/windows.rs (junctions, directory symlinks, ADS, device names, \\\\?\\ and UNC, startup profiles and AppData, git~1)", CI_CONN)],
  "PARTIAL_ON_HOST", ["windows: the catalogue's Windows Files cases (a junction swapped in during a write or a listing, file.txt:ads / CON / \\\\?\\ through Files ops, an item too large for the Recycle Bin, git~1 and a folder holding HEAD through Files) are not written (open item 27(a)); they need writing and a Windows runner or PC",
                      "residuals: open item 27(h); the Hub-core guard race with another program on that machine; the NFS/sshfs link-then-unlink instant"]),
 ("TM-20", "Oversized requests or messages", [
   S("m08-connector.json", "pre-auth limits: a text over 4 KiB and a binary frame before authentication close 4401"), S("m08-connector.json", "pre-auth timeout"),
   S("m08-connector.json", "TM-20: after hello.ack a 1.1 MiB text frame closes 4413"), S("m08-sync.json", "TM-20: a 65 KiB sync message closes with 4413"),
   S("m08-sync.json", "TM-20: 1.25 MiB + 1 to workspace/ops"), S("m08-pairing.json", "a device body over 4 KiB gives 413 too_large"),
   R("gateway", "api_v2::tests::device_routes_read_at_most_4_kib"), R("gateway", "link::tests::preauth_resources_are_bounded"), R("gateway", "link::tests::the_preauth_reader_stops_at_its_budget"),
   R("gateway", "workspace_ops::tests::bodies_are_read_after_the_session_check_and_capped"), R("connector", "tests/malicious_hub.rs::an_oversized_message_closes_4413_and_bad_frames_close_4400"),
   R("connector", "tests/malicious_hub.rs::a_reply_over_the_limit_is_answered_too_large"), R("protocol", "wire_connector::tests::binary_frames_carry_data_only"),
   R("protocol", "wire_connector::tests::upload_chunks_are_256_kib_of_base64url_at_most"), S(SEC, "TM-20: after hello.ack: a binary DATA frame of exactly 64 KiB")],
  "PASS_ON_HOST", []),
 ("TM-21", "Event flooding exhausting Hub memory", [
   R("connector", "events::tests::title_size_and_foreground_go_at_most_four_times_a_second"), R("connector", "events::tests::a_storm_owes_a_snapshot_instead_of_hitting_the_hub_limit"),
   R("connector", "tests/malicious_hub.rs::events_are_local_sanitized_stamped_coalesced_and_docs_debounced"), R("connector", "tests/malicious_hub.rs::a_request_flood_closes_4429"),
   S("m08-connector.json", "over 300 messages per second (burst 2000) closes 4429"), S("m08-sync.json", "of nine sockets of one session exactly one closes with 4429"),
   S("m08-sync.json", "40 messages at once close the socket with 4429"), S("m08-sync.json", "a cursor this Hub never sent gets resync gap and a snapshot"),
   R("gateway", "bus::tests::the_ring_is_bounded_by_count_and_bytes_and_an_evicted_cursor_resyncs"), R("gateway", "bus::tests::backlog_counts_the_bytes_a_socket_has_not_sent"),
   R("gateway", "bus::tests::sockets_are_capped_per_session_and_in_all"), R("gateway", "bus::tests::a_lagging_receiver_is_told"),
   R("gateway", "sync_ws::tests::a_socket_over_its_rate_is_refused"), R("gateway", "corewatch::tests::connector_terminals_are_capped"),
   R("gateway", "leases::tests::a_flood_of_doc_events_reads_the_document_at_most_twice"), R("gateway", "link::tests::credit_is_coalesced_and_kept_within_the_outbound_budget"),
   R("protocol", "wire_connector::tests::event_lines_follow_the_cursor_and_missed_snapshots"), S(SEC, "TM-21: an event storm")],
  "PARTIAL_ON_HOST", ["the desktop GUI's responsiveness during the storm is not measured (the storm runs on a sandbox core without the desktop window; the core's answer time to a second client is measured instead)"]),
 ("TM-22", "Stale controller leases blocking control", [
   R("protocol", "lease::tests::expiry_waits_30s_after_the_last_control_stream_and_grants_grace_on_start"), R("protocol", "lease::tests::release_expire_desktop_take_and_shutdown"),
   R("protocol", "lease::tests::grant_epoch_is_monotonic_across_clock_and_deletions"), R("gateway", "leases::tests::release_needs_the_holder_and_expiry_waits_30_s_after_the_last_control_stream"),
   R("gateway", "leases::tests::a_v1_stream_releases_when_it_closes_and_entries_found_at_start_get_30_s"), R("gateway", "leases::tests::v1_entries_an_earlier_hub_left_are_removed_on_the_first_read"),
   R("connector", "tests/control.rs::a_desktop_take_demotes_the_web_at_once_and_hands_the_pty_back_after_the_wait"), R("connector", "tests/control.rs::a_stream_closed_during_its_hand_back_keeps_the_pty_until_the_wait_passed"),
   R("connector", "tests/control.rs::a_reload_keeps_the_lease_and_the_pty_size_until_the_holder_is_back"), R("connector", "leases::tests::a_lost_channel_lets_go_once_someone_else_sizes_the_pty"),
   S("s10-e2e.json", "N3. a desktop take demotes the client in place"), S("s10-e2e.json", "N7. obs-1: the holder's socket closes"),
   S("m08-sync.json", "v1 across a graceful Hub restart"), S("m08-sync.json", "v1 across a Hub crash (SIGKILL)"), S(SEC, "TM-22: SIGKILL of desktop A's connector")],
  "PARTIAL_ON_HOST", ["the browser-SIGKILL case is run with a Node client's socket closing (N7), not a killed browser process",
                      "windows: the Windows desktop is not run (open item 11)"]),
 ("TM-23", "Reconnect races and input replay", [
   S("s10-e2e.json", "N8. no replay after a cutproxy pause"), S("s10-e2e.json", "N5. 50-round take race through the connector"), S("s10-e2e.json", "N1. an observer's input is dropped"),
   S("s10-e2e.json", "N6. input over the Hub's outbound budget"), S("m08-sync.json", "two observing Node clients take at once, 50 rounds"),
   S("m08-sync.json", "a stale controller"), S("m08-sync.json", "a repeated op_id gets the stored answer and starts nothing"), S("m08-sync.json", "op_log: the identical body sent again"),
   R("connector", "tests/control.rs::concurrent_takes_leave_exactly_one_holder_each_round"), R("connector", "tests/malicious_hub.rs::a_replayed_op_id_runs_once_and_stale_ones_expire"),
   R("connector", "tests/malicious_hub.rs::input_for_streams_that_do_not_exist_is_dropped_and_audited"), R("connector", "streams::tests::a_stale_or_twin_promotion_is_not_installed"),
   R("gateway", "leases::tests::fifty_take_races_leave_exactly_one_holder_with_increasing_epochs"), R("protocol", "wire_connector::tests::op_ids_run_once_and_replays_get_the_original_result"),
   T("cutproxy-test", "scripts/m08/cutproxy.test.mjs"), P("playwright-chrome.json", "setup, a real terminal by keyboard, reload keeps the program, nothing replayed"),
   P("playwright-chrome.json", "observe, take control in place, demotion, release"), T("web-unit", "web/src/app/core/terminal-socket.spec.ts (the whole web unit suite)")],
  "PASS_ON_HOST", ["N8 checks that the marker typed during the pause never arrives, not the catalogue's count-equality form"]),
 ("TM-24", "Agent-approval misuse", [
   R("connector", "tests/answers.rs::release_builds_answer_nothing"), R("connector", "tests/answers.rs::the_holder_answers_once_on_its_own_stream"),
   R("connector", "tests/answers.rs::answers_off_in_the_policy_are_refused_before_the_core"), R("connector", "tests/answers.rs::a_prompt_answered_before_a_restart_is_not_answered_again"),
   R("connector", "tests/answers.rs::a_change_after_the_claim_stops_the_key"), R("connector", "tests/answers.rs::an_answer_is_never_written_after_its_deadline"),
   R("connector", "streams::tests::an_answer_channel_is_the_holders_own_control_stream"), R("gateway", "agents::tests::an_answer_goes_once_on_the_tabs_own_stream"),
   R("gateway", "agents::tests::refusals_send_and_store_nothing"), R("gateway", "agents::tests::connector_refusals_and_lost_replies"),
   S("s11-e2e.json", "A5."), S("s11-e2e.json", "A6."), S("s11-e2e.json", "A7."), S("s11-e2e.json", "A8."), S("s11-e2e.json", "A9."),
   P("playwright-chrome.json", "Take control & answer"), T("web-unit", "web/src/app/core/terms.spec.ts Inbox buttons (TM-24) (the whole web unit suite)")],
  "PASS_ON_HOST", ["with fake test adapters only: no real provider adapter ships (open items 22(a), 22(e)); a real agent's prompt is not verified",
                   "windows: not run (ci-connector runs default features; the full answers.rs runs only with --features test-adapters, here)"]),
 ("TM-25", "Unauthorized provider launch or flag injection through the task", [
   R("connector", "tests/malicious_hub.rs::forbidden_ops_addresses_argv_and_paths_never_reach_the_core"), R("connector", "tests/workspace.rs::an_agent_start_is_gated_and_launched_by_the_same_login_shell"),
   R("connector", "agents::tests::a_one_word_task_cannot_name_a_subcommand"), R("connector", "agents::tests::the_gate_and_the_launch_use_the_same_login_shell"),
   R("protocol", "wire_connector::tests::check_task_is_the_start_routes_one_rule_set"), R("protocol", "wire_connector::tests::tasks_and_commit_messages_refuse_terminal_controls"),
   R("gateway", "workspace_ops::tests::terminal_start_input_is_checked_like_the_connector_path"), R("gateway", "workspace_ops::tests::hub_core_agent_starts_follow_the_connector_rules"),
   R("gateway", "api::tests::the_m07_start_refuses_task_flags_and_one_word_tasks_and_audits_them"), R("gateway", "registry::tests::launch_finds_an_agent_on_the_shell_path_and_keeps_literal_arguments"),
   S("s11-e2e.json", "A12. TM-25")],
  "PARTIAL_ON_HOST", ["open item 23 (deferred to the lead): on Hub-owned machines an agent that is not installed is not refused before the start (the login shell prints 'command not found'); not changed here",
                      "windows: agents.detect falls back to PATH/PATHEXT and the argv runs without a shell; not run (open item 22(c))"]),
 ("TM-26", "Credential leakage (logs, URLs, QR codes, backups, mods, setup token)", [
   S("m08-pairing.json", "audit and logs: pairing and device events recorded; no codes, seeds, session tokens or passwords"), S("m08-pairing.json", "hub.key is a 32-byte seed, mode 0600"),
   S("gateway-pairing.json", "the pairing code is in none of the connector's files"), R("connector", "tests/malicious_hub.rs::registry_pushes_are_sanitized_and_status_json_holds_no_secrets"),
   R("gateway", "auth::tests::sessions_expire_revoke_and_store_no_token"), R("gateway", "auth::tests::setup_needs_the_local_token_and_happens_once"),
   R("gateway", "hubkey::tests::the_key_is_created_once_private_and_stable"), R("gateway", "hubkey::tests::a_loosened_key_is_made_private_and_a_bad_one_refused"),
   S("m08-migrate.json", "0600"), R("connector", "paths::tests::atomic_writes_are_private_and_complete"), P("playwright-chrome.json", "pair a computer"),
   S(SEC, "TM-26: a scan of every file the run made"), S(SEC, "TM-26: the setup token file is gone once the owner exists"),
   C(".github/workflows/security-check.yml 'No secrets in any commit'", "security-check run 46117738428 on f6b4de8: success (gh, 2026-11-28T13:00:48+05:30)")],
  "PARTIAL_ON_HOST", ["person: turning REA_GW_LOG_SETUP_TOKEN off on the live tile is a person-authorized step (open item 6)",
                      "no QR code feature was found to test; 'mods never handle the seed' has no test"]),
 ("TM-27", "Audit-log content leakage or tampering", [
   S("m08-pairing.json", "audit rows for every pairing and device event, with the client address"), S("m08-files.json", "the desktop's audit records file and git writes"),
   R("connector", "tests/files.rs::writes_are_audited_without_paths_and_refusals_as_refused"), R("connector", "audit::tests::hub_supplied_fields_are_checked_and_noisy_kinds_cannot_flood"),
   R("connector", "audit::tests::file_and_git_writes_cannot_flood_the_audit"), R("connector", "audit::tests::stream_lines_have_their_own_budget"),
   R("connector", "streams::tests::stream_opens_and_ends_are_audited"), R("gateway", "api::tests::the_m07_routes_honour_the_registrys_holds_and_audit_their_writes"),
   S("s12-e2e.json", "7. d's audit has prefs_applied"), S("s11-e2e.json", "A12. TM-25"),
   S("m08-connector.json", "the revocation is audited (device_revoked)"), S("m08-connector.json", "the hijack is audited"),
   S(SEC, "TM-27: control: the holder's typed marker"), S(SEC, "TM-27: destructive op"), S(SEC, "TM-27: every destructive op of the run has its audit entry"),
   S(SEC, "TM-27: the markers typed during the run"), S(SEC, "TM-27: nor in the Hub log")],
  "PASS_ON_HOST", ["tampering: audit.jsonl relies on Files never writing the app home (TM-11 tests); its 5 MiB rotation can drop old lines"]),
 ("TM-28", "Login lockout or wrong attribution behind the tunnel", [
   R("gateway", "proxy::tests::headers_from_an_untrusted_peer_are_ignored"), R("gateway", "proxy::tests::a_trusted_peer_sets_the_client_address_with_x_forwarded_for"),
   R("gateway", "proxy::tests::behind_cloudflare_a_trusted_peer_sets_the_client_address"), R("gateway", "proxy::tests::a_client_supplied_cf_connecting_ip_through_a_non_cloudflare_proxy_is_ignored"),
   R("gateway", "proxy::tests::per_address_lockout_follows_the_real_client_behind_the_proxy"), R("gateway", "proxy::tests::ipv6_clients_are_limited_per_64"),
   R("gateway", "proxy::tests::malformed_or_duplicated_headers_fall_back_safely"), R("gateway", "proxy::tests::cidr_lists_are_exact"),
   R("gateway", "auth::tests::repeated_failures_are_rate_limited"), S("m08-pairing.json", "behind the trusted proxy, 5 failures from address A lock out A but not address B"),
   S("m08-pairing.json", "a client-supplied CF-Connecting-IP through the trusted proxy is ignored"), S("m08-pairing.json", "REA_GW_CLIENT_IP_HEADER=cf-connecting-ip"),
   S("m08-pairing.json", "without trusted proxies a client's CF-Connecting-IP and X-Forwarded-For are ignored")],
  "PASS_ON_HOST", ["person: the live tile (cloudflared peer) is not changed or tested (open item 6)", "proposed AR-7 (local accounts behind the trusted local proxy choose their address) is not in the AR table (open item 15); no test by nature"]),
 ("TM-29", "Automatic exposure of a new public connector or pairing endpoint", [
   S("m08-pairing.json", "owner toggle off: pairing requests, polls, self-revoke and the connector route are 404"), S("m08-pairing.json", "the owner turning connections off makes the routes 404 at once"),
   S("m08-pairing.json", "default deployment (REA_HUB_CONNECTORS unset/0)"), S("m08-pairing.json", "connectors on but no window open"),
   S("m08-pairing.json", "owner turns desktop connections on (step-up)"), S("m08-connector.json", "connectors off: the live links close"),
   S("m08-connector.json", "a socket authenticated before connectors were turned off"), R("gateway", "link::tests::the_upgrade_is_gated_before_anything_is_read"),
   R("gateway", "config::tests::hub_settings_from_the_environment_are_strict"),
   C("scripts/m08-migrate-drill.sh 'v2: connector and pairing routes are off (TM-29)' (CasaOS and self-host images)", "docs/evidence/m08/s18/drill-casaos.json (2026-11-26T18:45:02-18:45:29+05:30) and drill-selfhost.json (2026-11-26T18:45:47-18:46:17+05:30); images built from 1c6ab7b; not re-run (docker image builds)")],
  "PARTIAL_ON_HOST", ["the deployment drills (CasaOS and self-host images) are cited from S18 (images from 1c6ab7b), not re-run here (docker image builds)",
                      "person: Cloudflare Access / service token on the live tile and turning connectors on there (open item 8)"]),
 ("TM-30", "Same-user local processes reading the keystore, editing policy.json or typing past the lease", [
   S(SEC, "TM-30: AR-2"), T("web-unit", "web/src/app/ui/lease-banner.spec.ts (the whole web unit suite)")],
  "ACCEPTED_RISK", ["AR-2 (the same OS user on the owning machine is trusted; owner sign-off not signed): the documented negative test is recorded as OBSERVED, not as a control",
                    "'mods never handle the device secret' has no test"]),
 ("TM-31", "Desktops older than 0.8, or non-REA clients, ignore rea.control", [
   R("gateway", "machines::tests::machine_list_lines_need_an_alias_and_a_core_id"), R("gateway", "machines::tests::a_desktop_without_lease_support_is_never_reported_as_enforced"),
   S("m08-sync.json", "registry: the Hub container core is a machine keyed by its core_id"), R("connector", "tests/control.rs::a_control_stream_types_resizes_and_a_take_demotes_it_in_place"),
   S(SEC, "TM-31: a hello with desktop_lease_support=false"), T("web-unit", "web/src/app/core/terms.spec.ts honest route texts (the whole web unit suite)")],
  "PASS_ON_HOST", ["bug found and fixed here: the Machines API and sync bus said lease_enforced=true for a desktop whose hello said desktop_lease_support=false (gateway/src/machines.rs, link.rs)",
                   "the catalogue's Playwright check of the shared-input banner with desktop_lease_support=false is not written (the web text is unit-tested)",
                   "non-REA clients on the same session typing is AR-2"]),
]

# S19 review: every note is classified. Gap kinds keep a row from PASS; "outside target" names a
# limit that is not part of the row's test target in docs/ECOSYSTEM-SECURITY.md (it says why); "note"
# is information. A "note" whose text says not written / not tested / not run counts as a gap anyway.
GAP_KINDS = {"windows": "Windows", "person": "the person", "owner sign-off": "an owner sign-off", "not written": "a test not written",
             "not tested": "a part of the target not tested", "cited": "a part cited, not run here", "open item": "an open item"}
TEXT_GAP = re.compile(r"\bnot (yet )?(written|tested|run|re-run|measured)\b|\bhas no test\b", re.I)
NOTE_KINDS = {
 "windows: Credential Manager runs only": ("windows", None),
 "not separately testable: the 60 s hub_nonce": ("outside target", "outside the row's target (which lists a wrong key, a replayed proof, another hub_id, a skewed ts, a revoked device and a copied device.json): the 60 s hub_nonce lifetime is not separately testable (the 10 s pre-auth timeout closes first); the file-store opt-in badge (UI) has no test"),
 "not testable offline: the platform verifier": ("outside target", "outside the row's target (impostor_hub.rs: a TLS-valid Hub with another key, a welcome not bound to the nonce): the platform verifier against a public CA is not testable offline (no network, no public certificate here)"),
 "AR-1 (owner sign-off: not signed": ("owner sign-off", None),
 "the desktop's fingerprint display is cited": ("cited", None),
 "AR-4 (the owner approves": ("owner sign-off", None),
 "note: 'new devices start default-deny'": ("note", None),
 "not tested: cancelling an op in flight": ("outside target", "outside the row's target (link closed within 1 s, pid unchanged, marker counting, 4403 on reconnect, an audit row): cancelling an op in flight at the revoke has no dedicated check"),
 "AR-3 (a compromised Hub": ("owner sign-off", None),
 "residual open item 27(h)": ("open item", None),
 "windows: files.rs, narrowing.rs": ("windows", None),
 "the Windows runner's non-gating Hub unit-test step": ("outside target", "outside the row's target (the Hub ships for Linux only; its Windows unit-test step is non-gating): the Windows runner's Hub unit-test step failed this router test on f6b4de8 because of the CRLF checkout of the test's own source; fixed in api_v2.rs here, verified on Linux only, not yet run on Windows"),
 "the browser check runs in Chromium only": ("outside target", "outside the row's target (which names no browser): the browser check runs in Chromium only (Firefox and WebKit skip it; ci-web skips the hostile-core part: it needs a sandbox Hub)"),
 "the core itself kept no title": ("note", None),
 "Chromium only (Playwright grants clipboard": ("outside target", "outside the row's target (which names no browser): Chromium only, because Playwright grants clipboard permissions there; Firefox and WebKit skip it"),
 "the desktop crate's own decode test is cited": ("cited", None),
 "open item 26(c)": ("open item", None),
 "open item 26(f)": ("open item", None),
 "windows: the catalogue's Windows Files cases": ("windows", None),
 "residuals: open item 27(h)": ("open item", None),
 "the desktop GUI's responsiveness during the storm": ("not tested", None),
 "the browser-SIGKILL case is run with a Node client": ("not tested", None),
 "windows: the Windows desktop is not run": ("windows", None),
 "N8 checks that the marker typed during the pause": ("not tested", "the catalogue's count-equality form is not tested: N8 checks that the marker typed during the pause never arrives, not that the marker count equals the keystrokes delivered before the cut with zero duplicates"),
 "with fake test adapters only": ("outside target", "outside the row's target (which is the sandbox e2e with feature test-adapters and the fake agent): no real provider adapter ships (open items 22(a), 22(e)); a real agent's prompt is not verified"),
 "windows: not run (ci-connector runs default features": ("windows", "windows: not run, although the answer path runs in the connector on Windows desktops (ci-connector runs default features; the full answers.rs runs only with --features test-adapters, here)"),
 "open item 23 (deferred to the lead)": ("open item", None),
 "windows: agents.detect falls back": ("windows", None),
 "person: turning REA_GW_LOG_SETUP_TOKEN off": ("person", None),
 "no QR code feature was found to test": ("not tested", None),
 "tampering: audit.jsonl relies on Files": ("note", None),
 "person: the live tile (cloudflared peer)": ("outside target", "outside the row's target (unit and e2e: an untrusted peer's header ignored, a trusted peer's used, 5 failures from IP A do not lock out IP B): the live tile (cloudflared peer) is a deployment step for the person, not changed or checked here (open item 6)"),
 "proposed AR-7 (local accounts": ("outside target", "outside the row's target: proposed AR-7 (local accounts behind the trusted local proxy choose their address) is not in the AR table (open item 15); no test by nature"),
 "the deployment drills (CasaOS and self-host images)": ("cited", None),
 "person: Cloudflare Access / service token": ("person", None),
 "AR-2 (the same OS user": ("owner sign-off", None),
 "'mods never handle the device secret'": ("not tested", None),
 "bug found and fixed here": ("note", None),
 "the catalogue's Playwright check of the shared-input banner": ("not written", "the row's target ('a sandbox with desktop_lease_support=false shows the shared-input header') has no test: the catalogue's Playwright check of the shared-input banner is not written; the API and bus value (m08-security.mjs) and the web text (terms.spec.ts) are tested"),
 "non-REA clients on the same session typing is AR-2": ("note", None),
}
EXTRA_NOTES = {
 "TM-23": [("not tested", "the 50-round take race runs with two Node WebSocket clients (m08-sync) and through the connector (s10 N5), not with two browsers as the target says")],
}
def classify(tm, notes):
    out = []
    for n in notes:
        key = [k for k in NOTE_KINDS if n.startswith(k)]
        if len(key) != 1:
            raise SystemExit(f"unclassified note in {tm}: {n[:80]}")
        kind, text = NOTE_KINDS[key[0]]
        out.append((kind, text or n))
    return out + EXTRA_NOTES.get(tm, [])

# ---- the review round (S19 review: run after the review findings were fixed) ----
RVRUN = os.path.dirname(os.path.dirname(os.path.abspath(__file__))) + "/s19rv/run"
rvsteps = {}
if os.path.exists(f"{RVRUN}/steps.jsonl"):
    for line in open(f"{RVRUN}/steps.jsonl"):
        d = json.loads(line)
        rvsteps[d["name"]] = d
RAWREL = "docs/evidence/m08/s19/security/raw"
def raw_out(name): return f"{RAWREL}/official/out/{name}"
def raw_log(step): return f"{RAWREL}/official/logs/{steps[step]['log']}" if step in steps else None
def rv_out(name): return f"{RAWREL}/review/out/{name}"
REVIEW_OF = {"m08-security.json": [("m08-security.json", "rv-m08-security")],
             "m08-connector.json": [(f"m08-connector-{i}.json", f"rv-m08-connector-{i}") for i in range(1, 6)],
             "playwright-chrome.json": [("playwright-chrome.json", "rv-playwright")]}
DETAIL_ALWAYS = ("4409 hijack",)
def review_runs(kind, name, sub):
    runs = []
    for f, st in REVIEW_OF.get(name, []):
        if st not in rvsteps:
            continue
        if not os.path.exists(f"{RVRUN}/out/{f}"):
            runs.append({"file": rv_out(f), "step": st, "result": "NO OUTPUT", "rc": rvsteps[st]["rc"]})
            continue
        res, _ = (suite if kind == "suite" else pw)(f, sub, RVRUN + "/out")
        if res == "NOT FOUND" and kind == "pw":
            continue  # the review round ran three specs only
        s = rvsteps[st]
        r = {"file": rv_out(f), "step": st, "start": s["start"], "end": s["end"], "rc": s["rc"], "result": res}
        if kind == "suite" and (res not in ("PASS", "OBSERVED", "INFO") or any(k in sub for k in DETAIL_ALWAYS)):
            r["detail"] = " | ".join(suite_details(f, sub, RVRUN + "/out"))[:600]
        runs.append(r)
    return runs

def evaluate(entry):
    kind = entry[0]
    if kind == "rust":
        res, where = rust(entry[1], entry[2])
        return {"id": f"{ {'protocol': 'protocol/rea-protocol', 'connector': 'connector', 'gateway': 'gateway'}[entry[1]] }/{entry[2] if entry[2].startswith('tests/') else 'src: ' + entry[2]}",
                "result": res, "steps": [raw_log(w) for w in where], "newly_executed": res in ("PASS", "FAIL")}
    if kind == "suite":
        res, checks = suite(entry[1], entry[2])
        d = {"id": f"{entry[1].replace('.json', '')} > {entry[2]}", "result": res, "steps": [raw_out(entry[1])], "checks_matched": len(checks), "newly_executed": res not in ("NOT RUN", "NOT FOUND")}
        if res == "FAIL":
            d["official_detail"] = " | ".join(suite_details(entry[1], entry[2]))[:600]
        if res == "FAIL" and os.path.exists(f"{RUN}/out/followup-{entry[1]}"):
            fres, _ = suite(f"followup-{entry[1]}", entry[2])
            st = steps.get(f"followup-{entry[1].replace('.json', '')}", {})
            d["followup"] = {"result": fres, "file": raw_out(f"followup-{entry[1]}"), "start": st.get("start"), "end": st.get("end"), "rc": st.get("rc"),
                             "detail": " | ".join(suite_details(f"followup-{entry[1]}", entry[2]))[:600],
                             "why": "the suite run again after the official run with this check changed from ensure-running's running=true to started=true; that change rests on a hypothesis (the ~50 ms daemon can fall between two 50 ms polls), not on a demonstrated cause: the official run's detail did not say which condition failed"}
        rr = review_runs("suite", entry[1], entry[2])
        if rr:
            d["review_round"] = rr
        return d
    if kind == "pw":
        res, tests = pw(entry[1], entry[2])
        d = {"id": f"Playwright ({entry[1].replace('.json', '')}) > {entry[2]}", "result": res, "steps": [raw_out(entry[1])], "tests_matched": len(tests), "newly_executed": res in ("PASS", "FAIL", "PARTLY SKIPPED")}
        rr = review_runs("pw", entry[1], entry[2])
        if rr:
            d["review_round"] = rr
        return d
    if kind == "step":
        res, _ = step_ok(entry[1])
        return {"id": entry[2], "result": res, "steps": [raw_log(entry[1])], "newly_executed": entry[1] in steps}
    if kind == "cited":
        return {"id": entry[1], "result": "CITED (not run here)", "source": entry[2], "newly_executed": False}

def stepinfo(name):
    s = steps.get(name)
    if not s:
        return None
    d = {"step": name, "start": s["start"], "end": s["end"], "rc": s["rc"]}
    if name in cargo_totals:
        d.update(cargo_totals[name])
    return d

def only_running_false(detail):
    """The TM-08 4409 check's detail (S19 review form): every condition true, ensure-running running=false."""
    return '{"started":true,"state":true,"coreB":true,"onlineA":true}' in detail and '"running":false' in detail

BAD = {"FAIL", "NOT FOUND", "NOT RUN", "IGNORED", "SKIPPED", "PARTLY SKIPPED", "NO OUTPUT", "MIXED", "INCOMPLETE"}
def final_result(t):
    """The result that counts. A test the review round ran again (a changed, stronger check) counts
    with that result; a FAIL counts as FAIL unless at least 3 later runs (follow-up, review round)
    all passed, which is PASS_AFTER_UNEXPLAINED_FAIL (shown as such, never as a plain PASS)."""
    res = t["result"]
    fu = t.get("followup")
    rr = [r["result"] for r in t.get("review_round", [])]
    later = ([fu["result"]] if fu else []) + rr
    if res == "FAIL":
        return "PASS_AFTER_UNEXPLAINED_FAIL" if len(later) >= 3 and all(x == "PASS" for x in later) else "FAIL"
    if rr:
        if "FAIL" in rr:
            return "FAIL"
        if any(x in BAD or x.startswith("UNKNOWN") for x in rr):
            return "INCOMPLETE"
        return rr[0] if len(set(rr)) == 1 else "MIXED"
    return res

# The row statuses published before the review (the file this script wrote at 13:52, kept in the
# scratchpad as s19rv/tm-results.before-review.json).
_pre = os.path.dirname(os.path.dirname(os.path.abspath(__file__))) + "/s19rv/tm-results.before-review.json"
PUBLISHED = json.load(open(_pre))["summary"] if os.path.exists(_pre) else {}
rows = []
changed = []
for tm, threat, entries, category, raw_notes in ROWS:
    notes = classify(tm, raw_notes)
    tests = [evaluate(e) for e in entries]
    for t in tests:
        t["final"] = final_result(t)
    ran = [t for t in tests if t["newly_executed"]]
    finals = [t["final"] for t in tests]
    bad = [f for f in finals if f in BAD or f.startswith("UNKNOWN")]
    flaky = [t for t in tests if t["final"] == "PASS_AFTER_UNEXPLAINED_FAIL"]
    text_gaps = [x for k, x in notes if k == "note" and TEXT_GAP.search(x)]
    for x in text_gaps:
        print("WARN", tm, "a note reads as a gap and counts as one:", x[:80])
    gaps = sorted({GAP_KINDS[k] for k, _ in notes if k in GAP_KINDS} | ({GAP_KINDS["not tested"]} if text_gaps else set()))
    needs = sorted({k for k, _ in notes if k in ("windows", "person", "owner sign-off")})
    if "FAIL" in finals:
        status = "FAIL (a test of this row failed: see tests)"
    elif bad:
        status = "INCOMPLETE (" + ", ".join(sorted(set(bad))) + ": see tests)"
    elif category == "ACCEPTED_RISK":
        status = "ACCEPTED RISK (no control to pass; owner sign-off not given)"
    elif gaps:
        status = "PARTIAL (the tests run here passed; open: " + "; ".join(gaps) + ")"
    elif flaky:
        n = max(len(t.get("review_round", [])) + (1 if t.get("followup") else 0) for t in flaky)
        seen = any(only_running_false(r.get("detail", "")) for t in flaky for r in t.get("review_round", []))
        status = (f"PASS with a flaky history (one check failed once in the official run; it passed in all {n} later runs; "
                  + ("a review run that prints every condition showed the suspected race (ensure-running running=false, every other condition true), so the official failure is most likely that race, an inference: see open)"
                     if seen else "the official failure's cause is not confirmed: see open)"))
    else:
        status = "PASS (every test of the row's target ran here and passed)"
    before = PUBLISHED.get(tm, "")
    if before.split(" (")[0] != status.split(" (")[0]:
        changed.append((tm, before.split(" (")[0], status.split(" (")[0]))
    open_notes = [f"{k}: {x}" if k not in ("note",) and not x.startswith(k) else x for k, x in notes]
    if flaky:
        for t in flaky:
            rr = t.get("review_round", [])
            running = [('"running":true' in r.get("detail", "")) for r in rr]
            seen = [i + 1 for i, r in enumerate(rr) if only_running_false(r.get("detail", ""))]
            open_notes.append(f"flaky history ({t['id']}): FAIL in the official run, whole detail {t.get('official_detail', '')[:160]!r}: which condition failed was not printed. "
                              f"Suspected cause: ensure-running's 50 ms poll misses the ~50 ms hijacking daemon and answers running=false; the check now asserts started=true and prints every condition. "
                              f"Later runs: follow-up {t.get('followup', {}).get('result')}, review round {[r['result'] for r in rr]}; ensure-running answered running=true in {sum(running)} of {len(rr)} review runs"
                              + (f"; review run(s) {seen} showed exactly that race: running=false with started, the identity_conflict state, B's own core id and A online all true (the old check would have failed there with the same detail as the official run). "
                                 "That the official failure was this race is an inference (its detail did not name the condition), not a demonstrated fact; code reading agrees (gateway/src/link.rs closes an Identity::Conflict hello 4409 before the registry or A's link is touched)."
                                 if seen else "; the race was not reproduced, so the cause stays unconfirmed."))
    rows.append({"row": tm, "threat": threat, "row_status": status, "status_before_review": before, "needs": needs, "gaps": gaps,
                 "tests_newly_executed": len(ran), "tests_cited": len(tests) - len(ran), "tests": tests,
                 "open": open_notes, "notes_classified": [{"kind": k, "text": x} for k, x in notes]})

tree = open(f"{RUN}/tree.txt").read().splitlines()
review_tree = None
if os.path.exists(f"{RVRUN}/tree.txt"):
    rt = open(f"{RVRUN}/tree.txt").read().splitlines()
    review_tree = {"head": rt[0].split("=", 1)[1], "working_tree_diff_sha256": rt[1].split("=", 1)[1],
                   "files_sha256": {l.split()[1]: l.split()[0] for l in rt[2:] if len(l.split()) == 2 and len(l.split()[0]) == 64},
                   "note": "recorded at the review round's start (2026-11-28T14:10+05:30): the review changed gateway/tests/m08-security.mjs (TM-02 pattern and self-test, TM-13 every Origin form, TM-30 predicate), gateway/tests/m08-connector.mjs (the 4409 check prints every condition), scripts/m08/neutral-shell.sh (HISTFILE=) and scripts/m08-sandbox.sh (snapshot: ~/.bash_history size and mtime); no product code changed. After the review round (14:19:38) only a code comment in gateway/tests/m08-connector.mjs changed (above the 4409 check: 'not reproduced' replaced by what review run 4 showed), so that file's hash now differs from files_sha256"}
runs = []
for name in steps:
    runs.append(stepinfo(name))
def node_counts(name):
    d = suite_json(name)
    if d is None:
        return None
    rs = suite_results(name) or []
    c = {}
    for _, r in rs:
        c[r] = c.get(r, 0) + 1
    return c
suite_counts = {n: node_counts(n) for n in ["followup-m08-connector.json", "m08-security.json", "m08-connector.json", "gateway-pairing.json", "m08-pairing.json", "m08-sync.json", "m08-files.json",
                                             "m08-machines.json", "m08-migrate.json", "m07-e2e.json", "harness.json", "s8-e2e.json", "s10-e2e.json", "s11-e2e.json", "s12-e2e.json"]}
def node_counts_at(name, base):
    rs = suite_results(name, base)
    if rs is None:
        return None
    c = {}
    for _, r in rs:
        c[r] = c.get(r, 0) + 1
    return c
def pw_counts_at(name, base):
    ts = pw_tests(name, base)
    if ts is None:
        return None
    c = {}
    for _, st, _p in ts:
        c[st] = c.get(st, 0) + 1
    return c
pwc = {}
for n in ["playwright-chrome.json", "playwright-machines.json"]:
    ts = pw_tests(n)
    if ts is not None:
        c = {}
        for _, st, _p in ts:
            c[st] = c.get(st, 0) + 1
        pwc[n] = c

doc = {
  "slice": "S19", "part": "security pass (gate 28)", "label": "newly executed (the official run and its follow-up; the review round), cited where marked",
  "what": "Every threat-table row's tests, run in one newly executed run on this Linux host (jobs A Rust, B suites and web, C GUI suites; each through scripts/heavy.sh), plus the results cited from CI or earlier evidence where a test needs Windows or cannot run here. Per test: result and whether it was newly executed here; 'steps' and 'file' name the repository copy of the raw output (docs/evidence/m08/s19/security/raw/, paths redacted). S19 review: the suites the review findings changed were run again (review_round); the row status is computed from the tests and the classified notes ('final' is the result that counts).",
  "review_round": {"steps": [dict(name=n, **{k: v for k, v in x.items() if k != "name"}) for n, x in rvsteps.items()], "scripts": f"{RAWREL}/review/scripts/rv.sh (run as RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0 HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 2700 rv.sh)"} if rvsteps else None,
  "status_changes_in_review": [{"row": a, "before": b, "now": c} for a, b, c in changed],
  "tree": {"head": tree[0].split("=", 1)[1], "working_tree_diff_sha256": tree[1].split("=", 1)[1],
           "note": "HEAD plus this slice's uncommitted changes at the start of the official run (2026-11-28T13:11:24+05:30; the lead commits). After that start two tracked files changed: gateway/tests/m08-connector.mjs (the S19-SEC-3 test change, run again in the follow-up step) and docs/ECOSYSTEM-SECURITY.md (documentation only, saved 13:12:07). The recorded diff hash reproduces with both excluded: git diff -- . ':!gateway/tests/m08-connector.mjs' ':!docs/ECOSYSTEM-SECURITY.md' | sha256sum gave it at 2026-11-28T14:05+05:30, before the review round changed more files (see review_tree)."},
  "review_tree": review_tree,
  "run": {"first_step_start": min(s["start"] for s in steps.values()), "last_step_end": max(s["end"] for s in steps.values()),
           "steps": len(steps), "steps_failed": [n for n, s in steps.items() if s["rc"] != 0]},
  "result_values": {"PASS": "newly executed here and passed", "FAIL": "newly executed here and failed", "OBSERVED": "TM-30's documented negative test: the behaviour AR-2 describes was observed",
                    "INFO": "an observation, not a pass/fail check", "SKIPPED": "Playwright skipped it", "CITED (not run here)": "not executed in this run; the source says where it ran",
                    "NOT FOUND": "the test id was not found in this run's output (a mapping error to fix)", "IGNORED": "the test exists but was ignored in every step that ran it",
                    "PARTLY SKIPPED": "Playwright skipped some of the matched tests (not executed; blocks PASS)",
                    "PASS_AFTER_UNEXPLAINED_FAIL": "('final' only) FAIL in the official run, PASS in at least 3 later runs; the failure's cause is not confirmed"},
  "summary": {r["row"]: r["row_status"] for r in rows},
  "rows": rows,
}
os.makedirs(OUTDIR, exist_ok=True)
txt = json.dumps(doc, indent=1, ensure_ascii=False).replace(REPO, "<repo>").replace(HOME, "~")
open(f"{OUTDIR}/tm-results.json", "w").write(txt + "\n")
runsdoc = {"slice": "S19", "part": "security pass", "label": "newly executed",
           "scripts": f"{RAWREL}/official/scripts/{{a-rust,b-suites,c-gui,b2-connector,lib,base-lib}}.sh (copies, paths redacted), each job run as: RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0 HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 5400 <script> (cargo -j 2)",
           "raw": f"{RAWREL}/official/{{out,logs,steps.jsonl,tree.txt}}; the dev runs the findings cite: {RAWREL}/dev/; the review round: {RAWREL}/review/",
           "sandbox_roots": {"suites": "<repo>/.tools/m08/s19s", "gui_suites": "<repo>/.tools/m08/{s8,s10,s11,s12} (each GUI suite refuses any other root)"},
           "tree": doc["tree"], "review_tree": review_tree, "steps": runs, "cargo_totals": cargo_totals, "suite_counts": suite_counts, "playwright_counts": pwc,
           "review_round": {"steps": [dict(name=n, log=f"{RAWREL}/review/logs/{x['log']}", **{k: v for k, v in x.items() if k not in ("name", "log")}) for n, x in rvsteps.items()],
                            "suite_counts": {f: node_counts_at(f, RVRUN + "/out") for f in ["m08-security.json"] + [f"m08-connector-{i}.json" for i in range(1, 6)]},
                            "playwright_counts": pw_counts_at("playwright-chrome.json", RVRUN + "/out")} if rvsteps else None}
open(f"{OUTDIR}/runs.json", "w").write(json.dumps(runsdoc, indent=1).replace(REPO, "<repo>").replace(HOME, "~") + "\n")
probs = [(r["row"], t["id"], t["result"], "final " + t["final"]) for r in rows for t in r["tests"] if t["final"] in BAD or t["final"].startswith("UNKNOWN") or t["final"] != t["result"]]
for p in probs:
    print("PROBLEM", *p)
for r in rows:
    print(r["row"], r["status_before_review"].split(" (")[0], "->", r["row_status"][:70], r["tests_newly_executed"], r["tests_cited"])
print("CHANGED", changed)
