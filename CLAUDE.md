# Agent-Shell — provider failover + scheduler

## Structure
- Rust workspace, 7 crates under `crates/`.
- `agent-py/` is the Python sibling.
- `src/` at root is the top-level binary.

## Current baseline
- **399 tests** (verified 2026-05-29). `cargo test --workspace` must keep that count — a drop is a regression. (Was 208 at an earlier audit; the suite grew.)
- Openclaw rewrite with provider failover + scheduler is complete.
- Consolidated from 6 source projects (see `consolidation-plan.md` in history if present).

## Before declaring work done
1. `cargo fmt --all`
2. `cargo clippy --workspace -- -D warnings`
3. `cargo test --workspace` — full suite, not just affected crate
4. If Python touched in `agent-py/`, run its test suite too.

## Scope rule
Provider failover + scheduler logic is load-bearing. Don't refactor those paths without a clear ticket — the consolidation settled a lot of decisions.
