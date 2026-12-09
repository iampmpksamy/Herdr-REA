/**
 * The web's view of the M08 wire types. The source of truth is the Rust contract crate
 * `protocol/rea-protocol` (src/wire_sync.rs, src/wire_terminal.rs, src/edits.rs); these are the
 * same shapes as TypeScript, checked against the crate's own fixtures in the unit tests
 * (`sync-model.spec.ts`, `workspace-doc.spec.ts`). Hub → client types are read leniently: a field
 * the Hub adds later is ignored, a missing optional one is null.
 */

export type Topic = 'machines' | 'devices' | 'workspaces' | 'terminals' | 'leases' | 'inbox' | 'prefs' | 'pairing' | 'sync';
export const TOPICS: Topic[] = ['machines', 'devices', 'workspaces', 'terminals', 'leases', 'inbox', 'prefs', 'pairing', 'sync'];

export type Role = 'hub-container' | 'desktop' | 'server' | 'nas-host' | 'ssh-server';
export type Route = 'hub-core' | 'hub-ssh' | 'connector' | 'none';
export type MachineState =
  | 'online'
  | 'offline'
  | 'connecting'
  | 'needs_login'
  | 'unreachable'
  | 'identity_conflict'
  | 'revoked'
  | 'no_route'
  | 'pending_review';

export interface RootView {
  id: string;
  label: string;
}

export interface Capabilities {
  view?: boolean;
  layout_edit?: boolean;
  control?: boolean;
  start?: boolean;
  end?: boolean;
  files?: boolean;
  git?: boolean;
  agent_answer?: boolean;
  /** S14 narrowing: git writes (stage, unstage, commit, new worktrees); off when absent. */
  git_write?: boolean;
  [k: string]: unknown;
}

export interface Machine {
  machine_id: string;
  display_name: string;
  role: Role;
  route: Route;
  core_id: string | null;
  core_name: string | null;
  core_version: string | null;
  os: string | null;
  arch: string | null;
  hostname: string | null;
  owner_device: string | null;
  state: MachineState;
  state_since: number | null;
  why: string | null;
  last_seen: number | null;
  capabilities: Capabilities;
  roots: RootView[];
  reviewed: boolean;
  lease_enforced: boolean;
  app_version: string | null;
  rev: number;
}

export interface Device {
  device_id: string;
  kind: string;
  name: string;
  os: string;
  arch: string;
  app_version: string;
  connector_version: string;
  key_store: string;
  pubkey_fpr: string;
  scopes: string[];
  created: number;
  approved: number;
  last_seen: number | null;
  last_ip: string;
  online: boolean;
  expires: number;
  key_rotated: number | null;
  revoked: number | null;
  revoked_reason: string | null;
  machine_id: string | null;
  rev: number;
  /** A phone, tablet or watch (M10, kind `mobile`): `phone`, `tablet` or `watch`. */
  form?: string | null;
  /** A mobile device's model, as it reported it. */
  model?: string | null;
}

export interface WorkspaceSummary {
  machine_id?: string;
  core_id: string;
  version: number;
  stale: boolean;
  editable: boolean;
}

export interface LeaseHolder {
  label: string;
  kind: 'remote' | 'desktop';
  /** The receiving Hub session holds it (every tab of this browser session). */
  you: boolean;
}

export interface LeaseInfo {
  holder: LeaseHolder | null;
  epoch: number | null;
  /** False where the machine's desktop does not follow rea.control ("Shared input"). */
  enforced: boolean;
}

export interface LeaseView extends LeaseInfo {
  ref: string;
}

export interface AgentStatus {
  state: string;
  kind?: string | null;
  app?: string | null;
  msg?: string | null;
  title?: string | null;
  progress?: number | null;
}

export interface TerminalView {
  ref: string;
  machine_id: string;
  core_id: string;
  address: string;
  name: string | null;
  state: string;
  pid: number | null;
  created_ms: number;
  cwd: string;
  title: string;
  argv0: string | null;
  foreground: { pid: number; name: string } | null;
  status: AgentStatus | null;
  status_ms: number | null;
  turn: number;
  reported: boolean;
  labels: Record<string, string>;
  space_id: string | null;
  tab_id: string | null;
  pane_id: string | null;
  cols: number;
  rows: number;
  reason: string | null;
  exit_code: number | null;
  lease: LeaseInfo;
}

export type InboxKind = 'permission' | 'question' | 'auth' | 'error' | 'done';

export interface InboxItem {
  id: string;
  ref: string;
  machine_id: string;
  space_id: string | null;
  app: string | null;
  kind: InboxKind;
  msg: string;
  title: string;
  since: number;
  turn: number;
  actions: string[];
}

export interface PrefsState {
  values: Record<string, unknown>;
  revs: Record<string, number>;
}

export interface PairingRequest {
  request_id: string;
  name: string;
  kind: string;
  os: string;
  arch: string;
  app_version: string;
  connector_version?: string;
  key_store?: string;
  core_id?: string;
  core_id_short?: string;
  core_name?: string;
  core_version?: string;
  source_ip: string;
  created: number;
  age_ms?: number;
  expires_at: number;
  fingerprint: string;
  state: string;
  /** A phone's, tablet's or watch's request (M10, kind `mobile`). */
  form?: string;
  os_version?: string;
  model?: string;
}

export interface PairingState {
  window: { window_id: string; expires_at: number; failures?: number; open?: boolean } | null;
  requests: PairingRequest[];
}

export interface HubInfo {
  hub_id: string;
  name: string;
  version: string;
  connectors_enabled: boolean;
}

export interface Snapshot {
  type: 'snapshot';
  schema: number;
  epoch: string;
  seq: number;
  server_time_ms: number;
  hub: HubInfo;
  machines: Machine[];
  devices: Device[];
  workspaces: Record<string, WorkspaceSummary>;
  terminals: TerminalView[];
  leases: LeaseView[];
  inbox: InboxItem[];
  prefs: PrefsState;
  pairing: PairingState;
  sync: Record<string, unknown>;
}

export interface SyncEvent {
  type: 'event';
  epoch: string;
  seq: number;
  ts: number;
  topic: Topic;
  op: 'upsert' | 'delete';
  key: string;
  rev?: number;
  value?: unknown;
}

export interface Resync {
  type: 'resync';
  reason: 'gap' | 'epoch' | 'overflow' | 'schema';
}

export interface Heartbeat {
  type: 'heartbeat';
  epoch: string;
  seq: number;
}

export type HubMsg = Snapshot | SyncEvent | Resync | Heartbeat;

/** Per-machine sync health (`GET /api/v2/sync/status`, and the snapshot's `sync`). */
export interface MachineSync {
  route?: string;
  state?: string;
  last_snapshot_ms?: number | null;
  event_lag_ms?: number | null;
  rtt_ms?: number | null;
  doc_version?: number | null;
  conflicts_24h?: number | null;
  protocol?: string | null;
  core_version?: string | null;
  connector_version?: string | null;
}

// ---- rea-terminal.v2 ------------------------------------------------------------------------

export type StreamMode = 'control' | 'observe';
export type Fit = 'keep' | 'reflow';

export interface TerminalInfo {
  core_id: string;
  address: string;
  machine_id: string;
  cols: number;
  rows: number;
  state: string;
  pid: number | null;
  created_ms: number;
}

export type ServerMsg =
  | { type: 'hello'; protocol: string; terminal: TerminalInfo; mode: StreamMode; lease: LeaseInfo; fit: Fit }
  | { type: 'control'; mode: StreamMode; lease: LeaseInfo; reason: 'taken' | 'released' | 'expired' | 'granted' | 'local_take' }
  | { type: 'size'; cols: number; rows: number }
  | { type: 'exit'; code: number | null }
  | { type: 'lost'; reason: 'machine_offline' | 'hub_restart' | 'core_lost' | 'program_lost' | 'machine_revoked' }
  | { type: 'error'; code: string; message: string }
  | { type: 'pong' };

// ---- workspace edits and placement (edits.rs) ------------------------------------------------

export type Terminals = 'detach' | 'end';

export type WorkspaceEdit =
  | { op: 'space.rename'; space_id: string; name: string; expect_name?: string }
  | { op: 'space.set_folder'; space_id: string; folder: string }
  | { op: 'space.move'; space_id: string; index: number }
  | { op: 'space.remove'; space_id: string; terminals: Terminals }
  | { op: 'tab.rename'; tab_id: string; name: string; expect_name?: string }
  | { op: 'tab.move'; tab_id: string; space_id: string; index: number }
  | { op: 'tab.remove'; tab_id: string; terminals: Terminals }
  | { op: 'pane.close'; tab_id: string; pane_id: string; terminals: Terminals };

/** `place` of POST /machines/{id}/terminals: externally tagged, as serde writes `Place`. */
export type Place =
  | { new_space: { space_id: string; name: string; folder: string; tab_id: string; tab_name: string; pane_id: string } }
  | { new_tab: { space_id: string; tab_id: string; tab_name: string; pane_id: string } }
  | { split: { tab_id: string; target_pane_id: string; direction: 'right' | 'down'; pane_id: string; container_id: string } }
  | { none: Record<string, never> };

export interface StartedTerminal {
  ref: string;
  pid: number | null;
  created_ms: number | null;
  placed: boolean;
  space_id: string | null;
  tab_id: string | null;
}

// ---- machine import, duplicates, merge, forget, review (S13; rea_protocol::wire_sync) --------------

export type Classification = 'certain' | 'possible' | 'new';
export type DuplicateReason = 'same_core_id' | 'same_hostname';

export interface ImportCandidate {
  sighting_id: string;
  alias: string;
  core_id: string | null;
  host: string;
  target: string;
  seen_by: string;
  classification: Classification;
  match_machine_id?: string;
  reason?: DuplicateReason;
  state: string;
  last_seen: number;
  /** The target is an ssh target the Hub can dial itself (add_to_hub). */
  addable: boolean;
}

export interface ImportPreview {
  candidates: ImportCandidate[];
  asked: number;
  answered: number;
}

export type ImportAction = 'link' | 'add_to_hub' | 'ignore';

export interface ImportOutcome {
  sighting_id: string;
  ok: boolean;
  machine_id?: string;
  error?: { code: string; message: string };
}

export type HostKeyTrust = 'trusted' | 'unknown' | 'changed';

export interface HostKeyInfo {
  key_type: string;
  fingerprint: string;
}

/** POST /api/v2/machines/host-key: the key the machine shows now, as the Hub's ssh sees it. */
export interface HostKeyPreview {
  target: string;
  host: string;
  port: number;
  known_as: string;
  key_type: string;
  /** `SHA256:` + 43 base64 characters: what the owner compares and confirms. */
  fingerprint: string;
  keys: HostKeyInfo[];
  trust: HostKeyTrust;
  known: HostKeyInfo[];
  strict: string;
}

export interface SpacePreview {
  space_id: string;
  name: string;
  tabs: number;
  terminals: number;
}

export interface ReviewPreview {
  machine_id: string;
  spaces: SpacePreview[];
  terminals_live: number;
  duplicates: { machine_id: string; reason: DuplicateReason }[];
  conflicting_space_names: string[];
  prefs_differences: { key: string; hub: unknown; here: unknown }[];
  source: 'live' | 'none';
  note?: string;
  read_only_reason?: string;
  prefs_known: boolean;
}

export interface MergePreview {
  machine: Machine;
  into: Machine;
  allowed: boolean;
  refused?: { code: string; message: string };
  cores_moved: string[];
  alias_removed?: string;
  sightings_dropped: number;
  sightings_relinked: number;
}

export interface ForgetResult {
  machine_id: string;
  forgotten: boolean;
  alias_removed?: string;
  returns_on_connect: boolean;
}
