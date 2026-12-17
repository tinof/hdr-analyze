---
name: release
description: Prepare, preflight, or publish an HDR-Analyze version using the repository release checklist and verify the GitHub release artifacts.
---

# Release HDR-Analyze

Use [Releasing](../../../docs/RELEASING.md) as the checklist. Read the Release plan in [ROADMAP.md](../../../ROADMAP.md) and check the current [workflow](../../../.github/workflows/release.yml) and [version checker](../../../scripts/ci/release-version-check.sh). Identify the requested version and authorized phase from the user's request. If the version is open, propose it using the runbook's Versions table and confirm before changing files. Keep release preparation, pushing or merging a PR, dispatching the dry run, and tagging and publishing within the user's explicit authorization.

## Prepare

Start from an up-to-date `origin/main` in a clean checkout for the release PR. Verify that the proposed tag is new locally and remotely. Protect other work by using a separate checkout if needed. Follow the checklist for CHANGELOG, manifests, root and tool lockfiles, README and CITATION. The current version checker synchronizes the five shipped crates, including the two libraries, and checks the full candidate suffix. Apply the split version rules only after the runbook says they are in force. Follow the changelog headline, Highlights and Upgrade notes rules, and the project's media naming policy.

Run `scripts/ci/release-version-check.sh <tag>` and the [workflow contract](../../../.claude/workflow.md) gates on the prepared diff. The release PR uses the release commit subject and required trailers. Follow the authorized PR and merge workflow before publishing.

## Preflight and publish

On the clean merged `main` commit, verify CI and a successful Release dry run on the exact HEAD. If authorized and needed, dispatch `release.yml` on `main` and follow the run for that commit to completion. When the release changes analysis or mkvdovi, also verify CUDA parity and the RPU baseline comparison on the CUDA host as the runbook requires.

Run [release-check.sh](../../../scripts/release-check.sh) with the intended tag. Require all preflight evidence on the same HEAD before creating and pushing the annotated tag in the checklist. For a final version after an RC, run preflight again after the version bump, with a dry run on the new HEAD.

After pushing the tag, follow the tag-triggered run for that tag and commit to completion. Verify the published release state, provenance and assets against the workflow, including the checksum file and the Linux ARM64 build. Verify the documented install checks and record versioned RPU baselines as applicable. Report the tag, commit, run, release and any outstanding acceptance evidence.

Resolve failed prerequisites within the authorized phase before advancing. Use the runbook's recovery procedure for a failed release run. A published defect is fixed in a new release, and changes to a remote tag or release require explicit authorization.
