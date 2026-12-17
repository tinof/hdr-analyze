# Codex roadmap rollout pilot

The offline routing check used nine historical diffs and two control cases. It applied
the policy at 0f8b92a to the historical file lists. The gate selector ran in gates-only
mode with every model call stubbed to fail if invoked. The review tiers came from the
shared ship contract. The two controls checked the earlier look policy and cross-binary
hard classification without the analysis paths.

| Change | Commit | Review tier | Hard |
|---|---|---|---|
| Roadmap handoff | 6e3bbb0 | 1 | No |
| Look review policy | bcc365a | 2 | No |
| Advisor usage | ed96616 | 1 | No |
| Resume sentinel | 4289c9e | 2 | No |
| Analyzer CLI validation | d19a8b8 | 2 | No |
| CPU and CUDA parity | 7cd5b03 | 2 | Yes |
| L1 sidecar | 0233705 | 2 | Yes |
| Display trim preview | 01e47a5 | 2 | Yes |
| Look advisor | 5b2657c | 2 | Yes |

All 11 cases matched the expected policy. The small resume and CLI changes show why
review tier and build difficulty need separate tests.

## Matched exploration run

Both agents received the same question about the L1 sidecar writer, its mkvdovi reader
and l1_diff. The checkout contained only source from b833b8f, the parent of 0233705.
The prompt excluded Git history and the completed patch. Three evidence checks covered
the writer and version, the mkvdovi rejection, and the l1_diff version handling. First
pass also required tracing what the conversion pipeline does after a rejected sidecar.

| Role and model | Evidence checks | First pass |
|---|---|---|
| Scout, Luna High | 3/3 | Incomplete conversion trace |
| Explorer, Sol Medium | 3/3 | Passed |

The writer uses version 8. Both readers accept 1 through 8. The Explorer traced the
reuse path through the warning, remaining candidates and reanalysis. The lead checked
those claims in the pinned source. Team Eval aggregated one labeled attempt per role.

This pilot exercised one source-reading task. It did not measure token usage, elapsed
time, implementation gates, recovery success or review precision. The offline checks
exercised routing and do not estimate model performance.
