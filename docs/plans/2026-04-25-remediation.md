# Remediation Plan — Agent-Shell
Date: 2026-04-25
Source: /home/bbeierle12/Agent-Shell/.claude/audits/latest.json
Findings considered: 11 (filtered from 16 by severity >= MEDIUM)
Phases: 7
Estimated total effort: 482 minutes

Schema note: `latest.json` reports `schema_version: "1.0"`. The spec asks for exact `"1"`; treated as the same major version and proceeded. Flag if a stricter check is required.

Note on `depends_on`: no finding in the source set declares a `depends_on` field. Phase ordering is by severity tier and risk-isolation only, with the dependency-vulnerability cluster (Phase 1) intentionally placed first because clean Cargo.lock state should precede all subsequent test-running phases.

---

## Phase 1: Patch transitive dependency CVEs via `cargo update`
**Confidence:** HIGH
**Severity tier:** HIGH
**Score:** 2.000
**Effort estimate:** 39 minutes
**Autonomous:** YES

### Goal
Eliminate three stacked HIGH-severity RUSTSEC advisories pulled in transitively through reqwest/quinn/tantivy, with no source-code changes.

### Findings addressed
- [F001] RUSTSEC-2026-0037 quinn-proto 0.11.13 DoS (CVSS 8.7) (Cargo.lock) — fix: `cargo update -p quinn-proto` to >= 0.11.14; if lockfile resolution refuses, bump quinn or reqwest minimum versions in workspace Cargo.toml.
- [F002] RUSTSEC-2026-0041 lz4_flex 0.11.5 uninit-memory leak on decompression (CVSS 8.2) (Cargo.lock) — fix: `cargo update -p lz4_flex` to >= 0.11.6 within tantivy 0.22 compat, or upgrade tantivy.
- [F003] rustls-webpki 0.103.9 four stacked advisories (RUSTSEC-2026-0104/0099/0098/0049) (Cargo.lock) — fix: `cargo update -p rustls-webpki` to >= 0.103.13; all four advisories fixed there.

### Acceptance criteria
- `cargo audit` (or equivalent advisory check) no longer reports RUSTSEC-2026-0037, -0041, -0104, -0099, -0098, -0049.
- `Cargo.lock` shows quinn-proto >= 0.11.14, lz4_flex >= 0.11.6, rustls-webpki >= 0.103.13.
- `cargo build --workspace` succeeds.
- `cargo test --workspace` keeps the 399-passing baseline (no regression from 208 CLAUDE.md baseline).

### Test strategy
Run `cargo update -p <crate>` for each, then `cargo build --workspace && cargo test --workspace`. Confirm advisory IDs are gone from the audit tool output.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/Cargo.lock
- /home/bbeierle12/Agent-Shell/Cargo.toml (only if a minimum-version bump is required to unblock the lockfile resolution)

### Depends on
- none

---

## Phase 2: Fix clippy warnings blocking CI
**Confidence:** MEDIUM
**Severity tier:** HIGH
**Score:** 1.333
**Effort estimate:** 20 minutes
**Autonomous:** NO

### Goal
Make `cargo clippy --workspace --tests -- -D warnings` pass so the CI workflow stops failing on push.

### Findings addressed
- [F004] CI clippy fails with 3 warnings: agent-pty `from_str` shadows `FromStr` at player.rs:62; agent-search field-assignment-after-default at query.rs:239 and 243 (.github/workflows/ci.yml) — fix: rename `agent-pty::Player::from_str` to `from_recording_str`, build the agent-search `Query` via struct-init expression instead of mutate-after-default. Or add scoped `#[allow(...)]` with a justification comment if the rename has API ripple effects.

### Acceptance criteria
- `cargo clippy --workspace --tests -- -D warnings` exits 0 locally.
- No new warnings introduced elsewhere.
- `cargo test --workspace` still at 399 passing.
- If `from_str` is renamed, all internal callers updated; no external API was relying on the trait-shadowing version (verify with grep).

### Test strategy
Run clippy with the exact CI flags; then full workspace test to catch any rename ripple.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/crates/agent-pty/src/player.rs
- /home/bbeierle12/Agent-Shell/crates/agent-search/src/query.rs
- Any internal call sites of `Player::from_str` (TBD by grep during fix).

### Depends on
- none

---

## Phase 3: Remove panic in REPL active-session unwrap
**Confidence:** HIGH
**Severity tier:** MEDIUM
**Score:** 0.500
**Effort estimate:** 13 minutes
**Autonomous:** YES

### Goal
Stop the top-level REPL from panicking when the active session has been cleared between commands.

### Findings addressed
- [F005] `session_manager.active_session().unwrap()` at src/repl.rs:109 panics on race between `/clear` and next dispatch (src/repl.rs:109) — fix: replace unwrap with `.ok_or_else(|| anyhow!("no active session"))?` and propagate via the function's `Result<()>`, or fall back to creating a default session.

### Acceptance criteria
- No `unwrap()` on `active_session()` remains at src/repl.rs:109 (or equivalent line after edit).
- Manual or unit-test simulation of post-`/clear` dispatch returns a graceful error (or auto-creates a session) rather than panicking.
- `cargo test --workspace` at 399 passing.

### Test strategy
Add an inline test (or `#[cfg(test)]` repl helper) that calls the dispatch path with no active session and asserts a clean error or a recovered session — not a panic.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/src/repl.rs

### Depends on
- none

---

## Phase 4: Validate month input in monthly_report to remove unwrap panics
**Confidence:** HIGH
**Severity tier:** MEDIUM
**Score:** 0.333
**Effort estimate:** 20 minutes
**Autonomous:** YES

### Goal
Replace caller-trust unwraps in `agent-analytics::reports::monthly_report` with explicit validation so out-of-range month or year overflow returns an error instead of panicking.

### Findings addressed
- [F006] `NaiveDate::from_ymd_opt(...).unwrap()` panics on month outside 1..=12 or `year + 1` overflow (crates/agent-analytics/src/reports.rs:105) — fix: validate `month in 1..=12` at function entry, return `Result<String, AgentError>`; use `month.checked_add(1)` and handle `None` by rolling to next year explicitly.

### Acceptance criteria
- Function signature returns `Result<String, AgentError>` (or existing error type).
- Inputs with `month == 0`, `month == 13`, and `year == i32::MAX` produce `Err`, not panic.
- All existing call sites updated to handle the new `Result`.
- Inline tests cover the three error cases plus one happy path.
- `cargo test --workspace` at 399+ passing (allowing for added tests).

### Test strategy
Add `#[cfg(test)]` cases for: month=0 returns Err; month=13 returns Err; year=i32::MAX with month=12 returns Err; valid (2026, 4) returns Ok.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/crates/agent-analytics/src/reports.rs
- Any callers of `monthly_report` (TBD by grep).

### Depends on
- none

---

## Phase 5: Harden agent-server (CORS guard, ollama-proxy timeout, route test coverage)
**Confidence:** MEDIUM
**Severity tier:** MEDIUM
**Score:** 0.125
**Effort estimate:** 156 minutes
**Autonomous:** NO

### Goal
Close two security/error-handling holes in agent-server and back-fill route-handler tests so future regressions are caught before merge. Bundled because all three findings live in `crates/agent-server/`, share a single verification step (`cargo test -p agent-server`), and the two non-test fixes will need the new test scaffolding to be exercised anyway.

### Findings addressed
- [F007] 1131-line route handler module with zero inline tests; no integration test directory (crates/agent-server/src/routes.rs) — fix: add `#[cfg(test)] mod tests` covering sessions list/get/delete via `oneshot`, ollama-proxy `unwrap_or_default()` fallback path, and auth-token gating on terminal WS endpoint.
- [F010] `CorsLayer::permissive()` installed when `auth_token` is None; misconfig risk if bound to 0.0.0.0 (crates/agent-server/src/lib.rs:126) — fix: refuse to start when bind address is non-loopback and `auth_token` is None, OR keep CORS restricted to localhost origins regardless of auth_token state.
- [F011] Ollama-proxy reqwest client built with `.unwrap_or_default()` — silent loss of 5s timeout (crates/agent-server/src/routes.rs:411) — fix: map error to 503, OR `.expect("reqwest client builder cannot fail with timeout-only config")` so failure is loud, not silently degraded.

### Acceptance criteria
- F010: server startup with non-loopback bind + no `auth_token` fails fast with a clear error (or CORS layer is restricted to localhost regardless of auth state). Behavior covered by a unit test.
- F011: ollama-proxy client construction either propagates a 503 or panics with the documented `expect` message. No silent fallback to default `Client`.
- F007: new `#[cfg(test)]` block in routes.rs (or `tests/` dir) exercising: sessions CRUD `oneshot` round-trip, ollama-proxy fallback path (now testing F011 fix), auth-token gating on the terminal WS endpoint.
- `cargo test -p agent-server` adds at minimum 5 new test cases, all passing.
- `cargo test --workspace` keeps existing 399 passing plus the new tests.

### Test strategy
Run `cargo test -p agent-server` first to gate the bundle, then `cargo test --workspace` for regression confirmation. F010 verifiable via a startup unit test; F011 verifiable via a route handler test that injects a slow-Ollama mock.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/crates/agent-server/src/routes.rs
- /home/bbeierle12/Agent-Shell/crates/agent-server/src/lib.rs
- Possibly /home/bbeierle12/Agent-Shell/crates/agent-server/tests/ (new integration test directory)

### Depends on
- none

---

## Phase 6: Add core agent-loop dispatch tests
**Confidence:** HIGH
**Severity tier:** MEDIUM
**Score:** 0.0417
**Effort estimate:** 156 minutes
**Autonomous:** YES

### Goal
Establish regression coverage for the central message-tool-message dispatch loop in `agent-core` so future changes to provider failover or scheduler don't silently break every session.

### Findings addressed
- [F008] 541-line core agent dispatch loop has no inline tests and no integration test file (crates/agent-core/src/agent_loop.rs) — fix: add a test module covering tool-call dispatch with a mock provider, max-iteration cutoff, tool denylist enforcement, and error propagation when a tool returns AgentError.

### Acceptance criteria
- A new `#[cfg(test)] mod tests` (or `tests/agent_loop.rs` integration file) exercises all four enumerated cases.
- Mock provider implementation lives in test-only code (no production drift).
- `cargo test -p agent-core` adds at minimum 4 new test cases, all passing.
- `cargo test --workspace` retains the 399 baseline plus the new cases.

### Test strategy
Run `cargo test -p agent-core` to gate the phase; then full workspace test for regression.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/crates/agent-core/src/agent_loop.rs (or a new test file alongside it)
- Possibly /home/bbeierle12/Agent-Shell/crates/agent-core/tests/agent_loop.rs

### Depends on
- none

---

## Phase 7: Add sandbox executor unsafe-mode tests
**Confidence:** HIGH
**Severity tier:** MEDIUM
**Score:** 0.0833
**Effort estimate:** 78 minutes
**Autonomous:** YES

### Goal
Add regression coverage for the `SandboxMode::Unsafe` execution path (`exec_shell_unsafe`, `exec_python_unsafe`) — the route that runs arbitrary user commands directly and most needs guard tests.

### Findings addressed
- [F009] 278-line sandbox executor with no inline tests; Unsafe-mode branches at lines 44 and 61 execute user commands directly (crates/agent-tools/src/sandbox.rs) — fix: add `#[cfg(test)]` tests for `SandboxMode::Unsafe`: echo command captures stdout, non-zero exit code propagates, stderr separated. Use trivial commands so tests do not require Docker.

### Acceptance criteria
- New `#[cfg(test)] mod tests` exercises at minimum: echo-stdout capture, non-zero exit propagation, stderr/stdout separation.
- All tests use trivial commands (`echo`, `false`, `sh -c`) — no Docker dependency.
- `cargo test -p agent-tools` adds at minimum 3 new tests, all passing.
- `cargo test --workspace` retains 399 baseline plus the new cases.

### Test strategy
Run `cargo test -p agent-tools` to gate the phase; then full workspace test.

### Files expected to be touched
- /home/bbeierle12/Agent-Shell/crates/agent-tools/src/sandbox.rs

### Depends on
- none

---

## Approval summary

| Phase | Title | Confidence | Autonomous | Score |
|---|---|---|---|---|
| 1 | Patch transitive dependency CVEs via `cargo update` | HIGH | YES | 2.000 |
| 2 | Fix clippy warnings blocking CI | MEDIUM | NO | 1.333 |
| 3 | Remove panic in REPL active-session unwrap | HIGH | YES | 0.500 |
| 4 | Validate month input in monthly_report to remove unwrap panics | HIGH | YES | 0.333 |
| 5 | Harden agent-server (CORS guard, ollama-proxy timeout, route test coverage) | MEDIUM | NO | 0.125 |
| 6 | Add core agent-loop dispatch tests | HIGH | YES | 0.0417 |
| 7 | Add sandbox executor unsafe-mode tests | HIGH | YES | 0.0833 |
