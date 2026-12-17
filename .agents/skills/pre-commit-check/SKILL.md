---
name: pre-commit-check
description: Verify the local HDR-Analyze format, lint, and test gate before committing a change.
---

# Pre-commit check

Confirm the repository root and intended commit scope. Check staged and unstaged diffs separately so a workspace pass can be attributed to the actual commit candidate. When unrelated changes overlap the build or the index differs from the intended worktree contents, use an isolated checkout of the candidate or report the difference in what was checked.

Run the `gate` command from [the workflow contract](../../../.claude/workflow.md) at the repository root.

```bash
cargo fmt --all -- --check &&
cargo clippy --workspace --all-targets -- -D warnings &&
scripts/ci/test-gate.sh
```

The test wrapper builds the sibling analyzer and fails on unexpected skips. A raw `cargo test` or the installed pre-commit hooks alone do not provide that coverage. Run applicable path-triggered gates using the same contract's `## Gates` and `## Probes`. CI fallback applies where the contract specifies it.

If the task includes repairs, limit formatting and lint fixes to the assigned paths. A bug fix needs a regression test that fails on the parent and passes with the fix. Rerun the affected checks against the final candidate and inspect `git diff --check` and `git diff --cached --check`. Report each result, the paths changed by repairs, and any pending or unavailable coverage. Stage and commit only within the user's authorized scope.
