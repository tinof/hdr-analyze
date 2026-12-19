---
name: pre-pr-review
description: Run a Codex pre-PR review of an HDR-Analyze change against its specification and path-triggered checks, or run the builder self-check requested by ship.
---

# Pre-PR review

## Scope

Confirm the assigned checkout and capture the proposed patch, base commit, head commit and file list. In standalone mode use the requested base, otherwise the existing PR's base or the [workflow contract](../../../.claude/workflow.md) base. Refresh the upstream base when available and record the merge base of that ref and HEAD. When the intended change includes local edits, include the staged, unstaged and explicitly in-scope untracked files in the patch. Exclude unrelated work and keep any snapshot in private scratch space. Use an isolated snapshot if unrelated work could affect the checks. Standalone review needs no branch or commit changes.

Use the supplied roadmap step or ship specification for the requirements and acceptance gate. Read the relevant step of [ROADMAP.md](../../../ROADMAP.md) when a step is named. For other tasks use the requested behavior and evidence, and report a missing acceptance criterion if it materially limits the review.

## Native review and fixes

Spawn one native `reviewer` in a fresh context (`fork_turns="none"`). Give it the checkout, pinned patch or range, exact file list, specification, acceptance gate and applicable guidance. Pass the `## Code Review Rules` from the base's `AGENTS.md` and any changes to those rules in the patch. If the base lacks that section, use the working copy and identify it. Include the relevant `CLAUDE.md` domain rules. The reviewer works read-only and returns actionable regressions with severity, file and line, and a concrete failure scenario.

Confirm that the reviewed patch still matches the candidate before applying findings. Check findings against the actual code and reproduce where feasible. Use a native `verifier` when consequential findings or acceptance evidence need an independent check. The lead resolves findings, applies authorized fixes and reruns the affected checks. For each confirmed bug fix, demonstrate the regression on the parent and its pass on the fix. Review follow-up fixes that materially change behavior. For a claimed pure move, verify the move proof and unchanged test coverage as described in `CLAUDE.md`, and require the applicable L1 and RPU baseline evidence.

Report the reviewer, reviewed snapshot, and confirmed, rejected and deferred findings with their evidence. Report an incomplete required review as a blocker. A same-family pass supplies builder feedback and cannot satisfy the cold cross-family review required by ship.

## Finish

- **Ship builder self-check.** Return the scoped review result, verified fixes, unresolved findings and acceptance gaps to ship. Ship handles docs review, commits, gates, durable records and cold review. Leave completion and review labels to ship.
- **Standalone.** Recompute the file list after fixes. Run the workflow contract's `gate` and every triggered `## Gates` entry for the final candidate, following `gate-skip`, the entry's `where` policy and `## Probes`. Use the real test gate and keep its skip checks. Apply the specified acceptance checks and preserve the distinction between passed, failed, skipped by policy, left to CI and pending for lack of hardware or media. Return the base and candidate reviewed, findings, fixes, commands and results. A standalone report does not create reusable ship review evidence.

Read [Testing](../../../docs/TESTING.md) for coverage constraints. Keep real-media paths and names local. CUDA parity runs through `scripts/gpu-parity.sh` and remains pending where the `gpu` probe fails, and corpus-dependent acceptance requires the designated development corpus. Off a GPU host that script sends only git-tracked files. When the candidate has untracked files, run it with a temporary index, so that they are sent and the caller's index stays as it is:

```bash
index=$(mktemp) && cp "$(git rev-parse --git-path index)" "$index"
GIT_INDEX_FILE=$index git add -N -- <untracked candidate files>
GIT_INDEX_FILE=$index scripts/gpu-parity.sh; status=$?; rm -f "$index"; (exit "$status")
```
