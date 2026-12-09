//! Every limit of the M08 contract in one place. Sizes are bytes unless the name says otherwise;
//! times are milliseconds unless the name ends in `_S`.

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

// ---- herdr-core documents -------------------------------------------------------------------
/// doc.set refuses larger values (core: "at most 1 MiB when serialized").
pub const DOC_MAX_BYTES: usize = MIB;
/// `herdr-app` validation: JSON container nesting of the whole document (the document object is
/// level 1). Layout nodes take two levels each (node, children), so this allows about 29 levels of
/// splits; it keeps every document far below serde_json's 127-container parse limit even inside
/// the JSON-RPC and rea-connector.v1 envelopes that carry it.
pub const HERDR_APP_MAX_DEPTH: usize = 64;
/// `herdr-app` validation: nodes in the whole document (floating blocks included).
pub const HERDR_APP_MAX_NODES: usize = 20_000;
/// Space, tab and pane names written by edits, in characters after sanitizing.
pub const WORKSPACE_NAME_MAX_CHARS: usize = 64;
/// A space folder written by an edit, in bytes.
pub const FOLDER_MAX_BYTES: usize = 4096;
/// `rea.control` entries.
pub const REA_CONTROL_MAX_ENTRIES: usize = 512;

// ---- display text (sanitize) ----------------------------------------------------------------
/// Names, titles, labels shown to people.
pub const DISPLAY_NAME_MAX_CHARS: usize = 256;
/// OSC 7501 status messages and inbox messages.
pub const STATUS_MSG_MAX_CHARS: usize = 200;
/// A lease holder label.
pub const HOLDER_LABEL_MAX_CHARS: usize = 64;
/// Device names in pairing requests, hello (`device_name`, `hostname`) and registry pushes.
pub const DEVICE_NAME_MAX_CHARS: usize = 64;
/// Short tokens shown to people: versions, arch, os, states, roles, reasons.
pub const SHORT_TEXT_MAX_CHARS: usize = 64;
/// Entries of each list in a hello or policy (roots, start_roots, features, agents, adapters).
pub const HELLO_LIST_MAX: usize = 64;
/// Machines, and devices, in one registry push.
pub const REGISTRY_MAX_ENTRIES: usize = 1000;

// ---- rea-connector.v1 -------------------------------------------------------------------------
pub const CONNECTOR_MAX_TEXT: usize = MIB;
pub const CONNECTOR_MAX_BINARY: usize = 64 * KIB;
pub const CONNECTOR_PREAUTH_MAX_TEXT: usize = 4 * KIB;
pub const CONNECTOR_PREAUTH_MS: u64 = 10_000;
pub const CONNECTOR_MAX_STREAMS: u32 = 32;
pub const CONNECTOR_MAX_INFLIGHT: u32 = 32;
/// Terminals the Hub keeps for one connector core (snapshot and `ev created` alike): a hostile
/// core cannot grow the Hub's sync state without bound (TM-21). Over it the link closes 4413.
pub const CONNECTOR_TERMINALS_MAX: usize = 4096;
pub const HEARTBEAT_MS: u64 = 15_000;
pub const LINK_DEAD_MS: u64 = 45_000;
/// Upgrades per minute per trusted client IP.
pub const CONNECTOR_UPGRADES_PER_MIN: u32 = 30;
/// Hub → connector ops: 20 per second, burst 50.
pub const OPS_PER_SEC: u32 = 20;
pub const OPS_BURST: u32 = 50;
/// Messages in either direction: 300 per second, burst 2000.
pub const MSGS_PER_SEC: u32 = 300;
pub const MSGS_BURST: u32 = 2000;
/// Binary DATA frames connector → Hub (flow-controlled by credit, counted apart from the
/// messages above): over this the Hub closes 4429. The connector paces the DATA frames of all its
/// streams together at half of it.
pub const DATA_FRAMES_PER_SEC: u32 = 4000;
pub const DATA_FRAMES_BURST: u32 = 8000;
/// Docs whose serialized value exceeds this are sent as `doc.part` slices.
pub const DOC_PART_THRESHOLD: usize = 512 * KIB;
pub const DOC_PART_SLICE: usize = 256 * KIB;
/// Each `terminals` message stays under the text limit.
pub const TERMINALS_MESSAGE_MAX: usize = MIB;
/// Initial per-stream credit the Hub grants the connector.
pub const STREAM_CREDIT_INITIAL: usize = 256 * KIB;
/// The connector's writer interleaves streams in slices of this size.
pub const WRITER_SLICE: usize = 16 * KIB;
/// Outbound queue per link before events are dropped for a `missed` snapshot.
pub const LINK_OUTBOUND_QUEUE: usize = 8 * MIB;
/// title, size and foreground events: at most 4 per second per terminal.
pub const COALESCE_PER_SEC: u32 = 4;
/// Doc events are forwarded this long after the last core doc event.
pub const DOC_FORWARD_DELAY_MS: u64 = 100;
/// Interactive ops: |issued_at - hub time| at most this.
pub const ISSUED_AT_SKEW_MS: u64 = 15_000;
/// op_id deduplication.
pub const OP_DEDUPE_ENTRIES: usize = 10_000;
pub const OP_DEDUPE_MS: u64 = 24 * 3600 * 1000;
pub const TIMEOUT_DOC_MS: u64 = 15_000;
pub const TIMEOUT_START_MS: u64 = 30_000;
pub const TIMEOUT_FILES_GIT_MS: u64 = 60_000;
/// Reconnect backoff steps (seconds), ±20% jitter, reset after 60 s healthy.
pub const BACKOFF_S: [u64; 7] = [1, 2, 4, 8, 16, 30, 60];
pub const BACKOFF_JITTER_PCT: u64 = 20;
pub const BACKOFF_RESET_MS: u64 = 60_000;
/// 4401 is retried this many times before the state becomes auth_required.
pub const AUTH_RETRIES: u32 = 3;
/// 4404: retry every 5 minutes.
pub const DISABLED_RETRY_MS: u64 = 300_000;
/// Graceful shutdown completes within this.
pub const SHUTDOWN_MS: u64 = 3_000;
/// The connector's hc link to its local core: reconnect backoff from 0.5 s up to 30 s.
pub const CORE_BACKOFF_MIN_MS: u64 = 500;
pub const CORE_BACKOFF_MAX_MS: u64 = 30_000;
/// A browser's rea-sync.v1 socket: reconnect backoff from 0.5 s up to 30 s.
pub const SYNC_BACKOFF_MIN_MS: u64 = 500;
pub const SYNC_BACKOFF_MAX_MS: u64 = 30_000;
/// The connector's policy.json and inbox are polled this often (the kill switch acts within 2 s).
pub const POLICY_POLL_MS: u64 = 500;
/// remote_access=false shuts the link down within this.
pub const KILL_SWITCH_MS: u64 = 2_000;
/// agents.detect: one lookup's timeout, and how long its answer is cached.
pub const AGENTS_DETECT_TIMEOUT_MS: u64 = 5_000;
pub const AGENTS_DETECT_CACHE_MS: u64 = 60_000;
/// The connector's own files: audit.jsonl and connector.log rotate at this size, keeping
/// `AUDIT_FILES` files of audit (the live one included).
pub const AUDIT_ROTATE_BYTES: u64 = 5 * 1024 * 1024;
pub const AUDIT_FILES: usize = 3;
pub const LOG_ROTATE_BYTES: u64 = 5 * 1024 * 1024;
/// input_refused is audited at most once per minute per link.
pub const INPUT_REFUSED_AUDIT_MS: u64 = 60_000;

// ---- authentication and pairing -----------------------------------------------------------------
/// |ts - now| for challenges, proofs, pairing requests and polls.
pub const AUTH_SKEW_MS: u64 = 120_000;
/// A hub_nonce is valid this long, once.
pub const HUB_NONCE_TTL_MS: u64 = 60_000;
pub const NONCE_BYTES: usize = 32;
pub const PAIRING_WINDOW_MS: u64 = 600_000;
pub const PAIRING_REQUEST_MS: u64 = 600_000;
pub const PAIRING_MAX_FAILURES: u32 = 5;
pub const PAIRING_BODY_MAX: usize = 4 * KIB;
pub const PAIRING_PER_IP_PER_10MIN: u32 = 5;
pub const PAIRING_GLOBAL_PER_HOUR: u32 = 10;
pub const PAIRING_POLL_MS: u64 = 3_000;
pub const CREDENTIAL_LIFETIME_MS: u64 = 90 * 24 * 3600 * 1000;
pub const ROTATION_INTERVAL_MS: u64 = 30 * 24 * 3600 * 1000;
pub const PREV_KEY_VALID_MS: u64 = 24 * 3600 * 1000;
pub const REAUTH_MS: u64 = 10 * 60 * 1000;
pub const SESSION_REVALIDATE_MS: u64 = 30_000;

// ---- mobile devices (M10, ADR-21) -----------------------------------------------------------
/// A P-256 public key on the wire: the uncompressed point `04 || X || Y`.
pub const MOBILE_PUBKEY_BYTES: usize = 65;
/// A P-256 signature on the wire: `r || s`.
pub const MOBILE_SIG_BYTES: usize = 64;
/// The longest `Authorization: Rea-Mobile ...` value the Hub reads.
pub const MOBILE_CREDENTIAL_MAX: usize = 512;
/// The longest path and query a mobile request may sign.
pub const MOBILE_TARGET_MAX: usize = 2048;
/// A mobile credential lapses this long after its last use ([`CREDENTIAL_LIFETIME_MS`]); a use
/// with less than this left extends it to the full lifetime again.
pub const MOBILE_EXTEND_BELOW_MS: u64 = 60 * 24 * 3600 * 1000;
/// Signed requests of one mobile device: a token bucket.
pub const MOBILE_REQS_PER_SEC: u32 = 20;
pub const MOBILE_REQS_BURST: u32 = 60;
/// Refused mobile requests (a bad signature, an unknown device) are audited at most this often
/// per address (an IPv6 /64) and overall in ten minutes; the rest are refused without a row, so
/// a flood cannot grow the audit table. Nobody is locked out by them: a request that verifies
/// is always served.
pub const MOBILE_BAD_AUDIT_PER_IP_PER_10MIN: u32 = 30;
pub const MOBILE_BAD_AUDIT_PER_10MIN: u32 = 300;
/// `last_seen` of a mobile device is written at most this often.
pub const MOBILE_SEEN_EVERY_MS: u64 = 60_000;

// ---- leases ---------------------------------------------------------------------------------
/// A remote entry expires this long after its holder has no control stream.
pub const LEASE_EXPIRY_MS: u64 = 30_000;
/// CAS attempts for rea.control writes.
pub const LEASE_CAS_ATTEMPTS: usize = 5;
/// CAS attempts for herdr-app edits (then conflict_exhausted).
pub const EDIT_CAS_ATTEMPTS: usize = 3;

// ---- streams --------------------------------------------------------------------------------
/// stream.resize and rea-terminal.v2 resize bounds.
pub const COLS_MIN: u16 = 10;
pub const COLS_MAX: u16 = 500;
pub const ROWS_MIN: u16 = 4;
pub const ROWS_MAX: u16 = 300;
pub const HISTORY_MAX: u32 = 2000;
pub const READ_LINES_MIN: u32 = 1;
pub const READ_LINES_MAX: u32 = 200;
/// Initial credit for an events.subscribe channel (the desktop uses the same).
pub const CORE_EVENT_CREDIT: usize = MIB;
/// One JSON line on an event channel; longer lines end the subscription.
pub const CORE_EVENT_LINE_MAX: usize = 16 * MIB;
/// Client input per rea-terminal.v2 binary message.
pub const CLIENT_INPUT_MAX: usize = 64 * KIB;

// ---- terminal.start, files, git ----------------------------------------------------------------
pub const TASK_MAX_BYTES: usize = 4 * KIB;
pub const PREVIEW_MAX: usize = MIB;
pub const UPLOAD_MAX: usize = 25 * MIB;
pub const DOWNLOAD_MAX: usize = 100 * MIB;
pub const TRANSFER_CHUNK: usize = 256 * KIB;

// ---- rea-sync.v1 and the Hub API -----------------------------------------------------------------
pub const RING_EVENTS: usize = 4096;
pub const RING_BYTES: usize = 8 * MIB;
pub const CLIENT_SOCKET_CAP: usize = MIB;
pub const SYNC_HEARTBEAT_MS: u64 = 15_000;
pub const WORKSPACE_OPS_BODY_MAX: usize = 1_310_720; // 1.25 MiB
pub const API_BODY_MAX: usize = 256 * KIB;
pub const PREFS_SETTLE_MS: u64 = 2_000;
/// Shared preferences (S12): changes in one PATCH or one `prefs.local` (the allow-list's size).
pub const PREFS_CHANGES_MAX: usize = 14;
/// One preference value, serialized (favorites: 500 space refs).
pub const PREF_VALUE_MAX_BYTES: usize = 64 * KIB;
/// `prefs.local` messages a connector may send: per second and burst (a desktop writes its
/// settings file at most a few times a second; the connector polls it every 500 ms).
pub const PREFS_LOCAL_PER_SEC: u32 = 5;
pub const PREFS_LOCAL_BURST: u32 = 20;
/// The largest `settings.json` the connector reads or edits.
pub const SETTINGS_FILE_MAX: u64 = 256 * KIB as u64;
/// Connector CLI commands always return within this.
pub const CLI_TIMEOUT_MS: u64 = 15_000;
/// Clients narrower than this need step-up to end a terminal (UI rule).
pub const PHONE_MAX_WIDTH_PX: u32 = 760;

// ---- Hub bookkeeping ---------------------------------------------------------------------------
/// workspace_cache rows are written at most this often per machine (and on link close).
pub const WORKSPACE_CACHE_WRITE_MS: u64 = 10_000;
/// Forgotten machines keep a tombstone this long.
pub const TOMBSTONE_MS: u64 = 30 * 24 * 3600 * 1000;
/// device_connected is audited at most this often per device.
pub const DEVICE_CONNECTED_AUDIT_MS: u64 = 3600 * 1000;
/// The Hub polls its own core's machine.list this often.
pub const MACHINE_LIST_POLL_MS: u64 = 5_000;

// Related limits stay consistent (checked at compile time).
const _: () = {
    assert!(DOC_PART_THRESHOLD < CONNECTOR_MAX_TEXT && DOC_PART_SLICE <= DOC_PART_THRESHOLD);
    assert!(DOC_MAX_BYTES <= WORKSPACE_OPS_BODY_MAX);
    assert!(WRITER_SLICE <= CONNECTOR_MAX_BINARY && CLIENT_INPUT_MAX <= CONNECTOR_MAX_BINARY);
    // Under Cloudflare's 100 s idle limit.
    assert!(LINK_DEAD_MS >= 3 * HEARTBEAT_MS && LINK_DEAD_MS < 100_000);
    assert!(WORKSPACE_OPS_BODY_MAX == 5 * MIB / 4);
    assert!(HUB_NONCE_TTL_MS <= AUTH_SKEW_MS);
    // The kill switch: two polls fit in its budget.
    assert!(2 * POLICY_POLL_MS <= KILL_SWITCH_MS && CORE_BACKOFF_MIN_MS < CORE_BACKOFF_MAX_MS);
};
