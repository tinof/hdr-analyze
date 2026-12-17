---
name: build-and-test
description: Check formatting, lint, build release binaries, and run the HDR-Analyze workspace test gate after code changes or on request.
---

# Build and test HDR-Analyze

Use the assigned checkout. Read [CLAUDE.md](../../../CLAUDE.md) for workspace prerequisites and [the workflow contract](../../../.claude/workflow.md) for path-triggered checks. Run from the repository root.

For a focused check while editing, run `scripts/ci/test-gate.sh target/test-gate-focused.log <test-filter>`. It builds the sibling analyzer needed by mkvdovi integration tests, checks for unexpected skips, and fails if the filter matches zero tests.

Run the full cycle in this order.

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo build --release --workspace`
4. `scripts/ci/test-gate.sh`

Run any additional gates triggered by the changed paths in the workflow contract. Some tools have their own manifests, and CUDA parity requires the GPU probe and cannot be left to CI. Apply the contract's probe and CI rules and report outstanding checks.

On failure, identify the command, error and relevant log. If the task includes repairs, fix failures within scope, run the focused check, then rerun the affected full cycle and gates on the final state. Report which commands passed, failed or could not run. The test gate writes `target/test-gate.log` by default. See [Testing](../../../docs/TESTING.md) for fixtures and prerequisites. Follow the project dev-refresh guidance for changes affecting installed binaries.
