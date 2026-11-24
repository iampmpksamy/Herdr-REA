# Advanced orchestration backlog

Audit: 2026-11-24, source based on v0.5.0 plus M06 changes. Original authority is the M04
master prompt in `reference/ChatGPT - Chat & Prompt/App Roadmap Planning.md`, sections C–U.
The later M04 coding-agent release implements a smaller scope. A Delegate dialog is not a
workflow engine. No automatic delegation, paid benchmarking, provider switch or worktree creation
was performed in this audit.

`IN_PROGRESS` below means a partial prerequisite exists; it does not imply active implementation
or acceptance of the original requirement. Future assignment is proposed, not a published roadmap
change. M06 preserves current launch/status behavior; it does not absorb this platform expansion.

| ID | Original requirement | State / current source | Available evidence | Dependencies | Security requirement | Proposed milestone |
|---|---|---|---|---|---|---|
| AO-01 | Central agent registry | IN_PROGRESS: `src/programs.rs`, `defaults/programs.json`, `knownAgents` | M04 discovery and launch tests | Runtime capability records, schema | No credentials in registry; honest installed/auth states | M10 orchestration foundation |
| AO-02 | Independent Brain and Builder selection | NOT_STARTED: no role assignment model found | None; Delegate agent picker is not independent roles | AO-01, AO-03 | Never silently switch providers | M10 |
| AO-03 | Provider adapter framework | IN_PROGRESS: program/run/match/task descriptors and `delegate/plan.js` permission switches | 9 Delegate tests; M04 real CLI smoke evidence | Versioned capabilities, provider errors | Preserve each provider's approval/auth controls | M10 |
| AO-04 | Structured task decomposition | NOT_STARTED: freeform task text in `delegate/main.js` | No schema/decomposition test | AO-02, AO-05 | Validate generated plans as untrusted data | M10 |
| AO-05 | Persistent workflows | NOT_STARTED: no workflow document/store found | `shared.json` is mod/UI storage, not workflow evidence | Versioned schema, transactions | Workspace-scoped state; secret redaction | M10 |
| AO-06 | Dependency graph scheduler | NOT_STARTED: no DAG executor found | No scheduler tests | AO-04/05 | Bounded concurrency and cycle detection | M10 |
| AO-07 | Automatic task delegation | IN_PROGRESS: manual `delegate/main.js` + `plan.js` | Parent/helper M04 smoke, 9 assertions | AO-05/06/14 | Enforced access/approval before dispatch | M10 |
| AO-08 | Agent communication protocol | IN_PROGRESS: core `hc send`, parent terminal IDs | Historical parent/helper round trip | Structured envelopes, durable delivery | Validate sender/task identity, deduplicate | M10 |
| AO-09 | Benchmark-based agent selection | NOT_STARTED: app frame `src/bench.rs` is not a provider benchmark | No provider benchmark evidence | AO-03/16 | Disposable repos, explicit spend authorization | M11 routing |
| AO-10 | Smart routing | NOT_STARTED: no task-aware router found | No routing tests | AO-09, capability policies | Approval for provider fallback and data transfer | M11 |
| AO-11 | Prompt Manager | IN_PROGRESS: `delegate/plan.js` assembles task text | 9 builder assertions; no versioned prompt store | AO-04/05 | Prompt injection boundaries, template review | M10 |
| AO-12 | Shared project context store | IN_PROGRESS: `src/mods.rs` shared UI storage; core docs | No task-context provenance/ACL tests | Workspace scope, AO-05 | No unrelated private-file ingestion | M10 |
| AO-13 | Task-specific worktree isolation | IN_PROGRESS: manual `mods/worktree/main.js` | Existing worktree tests, no task ownership tests | AO-05/06 | Confine worktrees; reviewed integration; preserve user edits | M10 |
| AO-14 | Workflow approvals | IN_PROGRESS: Delegate permission flags and confirmation UI | Claude/Codex flag assertions; historical plan approval changes mode | Durable approval records, AO-05 | No bypass switches; approval tied to exact action | M10 |
| AO-15 | MCP integration | NOT_STARTED: no app MCP client/connection registry found | No MCP integration tests | AO-03/14 | Explicit tool grants, credential isolation, prompt injection defenses | M11 |
| AO-16 | Budget/resource controls | NOT_STARTED: no workflow quota ledger found | No spending-limit tests | Provider accounting, AO-05 | Hard limits and stop conditions; no silent extra spend | M11 |
| AO-17 | Workflow recovery | NOT_STARTED: `src/rea_lost.rs` is a process-loss ledger, not resumable workflows | 9 lost-program tests + M05 historical lifetime evidence | AO-05/06/08/14 | Never replay commands or approvals after reconnect/reboot | M11 |
| AO-18 | Workflow control center | IN_PROGRESS: agents sidebar/status, Delegate dialog | M04 status evidence, no workflow graph UI | AO-01/05/06 | Show only confirmed runtime state | M10–11 |

Search scope: own `src/` and `defaults/`, plus current M04/M05 reports and historical prompt.
Generated `docs/evidence/m06/orchestration-source-scan.log` records relevant hits. Absence of a
dedicated subsystem in this audit is not proof about unrelated private branches or future code.

## GitHub Project synchronization

Requested target: Project 8, owner iampmpksamy. **BLOCKED**: `gh project item-list` fails at the
configured proxy and the available connector cannot read the repository. No existing milestones
were deleted or rewritten. Use the stable AO IDs above to add draft backlog items once access is
available, first reading existing items to avoid duplicates. Do not mark the broader original M04
complete based on the smaller released coding-agent scope. This table is the reviewable local
roadmap update awaiting authorized remote access; it is not a claim that Project 8 was changed.
