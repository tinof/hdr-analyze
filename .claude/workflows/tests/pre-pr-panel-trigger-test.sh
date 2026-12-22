#!/usr/bin/env bash
# Tests for the high-risk rule and gate list of ../pre-pr-panel.js, through its gatesOnly mode (no
# agents start), and for the reviewers of a full run with stub agents. The script runs under node
# with stub workflow globals. Expected values come from .claude/workflow.md: a diff is high-risk
# when it touches a `## Tier 2 paths` file that needs CUDA parity, the L1 gate or a contract check.
#
# Usage: .claude/workflows/tests/pre-pr-panel-trigger-test.sh   (needs node)
set -u
here=$(cd "$(dirname "$0")" && pwd)
command -v node >/dev/null || { echo "FAIL node not found"; exit 1; }
node - "$here/../pre-pr-panel.js" <<'EOF'
const fs = require('fs')
const src = fs.readFileSync(process.argv[2], 'utf8').replace(/^export const meta\b/m, 'const meta')
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor
const run = args => {
  const stub = () => { throw new Error('gatesOnly must start no agent') }
  return new AsyncFunction('args', 'log', 'agent', 'parallel', 'pipeline', 'phase', src)(
    args, () => {}, stub, stub, stub, stub)
}
let fails = 0
const check = (name, ok) => { console.log((ok ? 'ok   ' : 'FAIL ') + name); if (!ok) fails++ }
const cases = [
  // [name, files, expected highRisk]
  ['docs only', ['docs/CI.md', 'CLAUDE.md'], false],
  ['review tooling only', ['.claude/workflows/pre-pr-panel.js'], false],
  ['analysis code', ['hdr_analyzer_mvp/src/analysis/histogram.rs'], true],
  ['composer code', ['dovi84_composer/src/bt2100_v1.rs'], true],
  ['analyzer cli', ['hdr_analyzer_mvp/src/cli.rs'], true],
  ['mkvdovi external', ['mkvdovi/src/external.rs'], true],
  ['mkvdovi pipeline', ['mkvdovi/src/pipeline/convert.rs'], true],
  ['l1_diff', ['tools/l1_diff/src/main.rs'], true],
  ['RPU builder', ['dovi_rpu_builder/src/lib.rs'], true],
  ['PQ histogram dump writer', ['hdr_analyzer_mvp/src/pq_hist_dump.rs'], true],
  ['display_sim', ['tools/display_sim/src/sim.rs'], true],
  ['libplacebo build script', ['scripts/build-libplacebo.sh'], true],
  ['another script', ['scripts/rpu-baseline.sh'], false],
  ['mkvdovi injector', ['mkvdovi/src/inject/interleave.rs'], true],
  ['mkvdovi injector as one file', ['mkvdovi/src/inject.rs'], true],
  ['nested look module', ['mkvdovi/src/look/trims/level8.rs'], true],
  ['similar directory outside look', ['mkvdovi/src/lookalike/mod.rs'], false],
  ['single file outside look directory', ['mkvdovi/src/look.rs'], false],
  ['another mkvdovi module', ['mkvdovi/src/injector_notes.rs'], false],
]
;(async () => {
  for (const [name, files, want] of cases) {
    const r = await run({ base: 'origin/main', files, gatesOnly: true })
    check(`${name}: highRisk ${want}`, r && r.gatesOnly === true && r.highRisk === want)
  }
  // A full run with stub agents: which reviewers start, and on which model.
  const full = async extra => {
    const started = []
    const agent = async (prompt, o) => { started.push(o); return { findings: [] } }
    const pipeline = (items, f) => Promise.all(items.map(f))
    const parallel = fs => Promise.all(fs.map(f => f()))
    const args = { base: 'origin/main', files: ['hdr_analyzer_mvp/src/analysis/histogram.rs'], ...extra }
    const r = await new AsyncFunction('args', 'log', 'agent', 'parallel', 'pipeline', 'phase', src)(
      args, () => {}, agent, parallel, pipeline, () => {})
    return { r, started }
  }
  const lenses = x => x.started.map(o => o.label).sort().join()
  const spec = await full({ specFile: '/tmp/spec.md' })
  check('full run: three lenses and the spec lens', lenses(spec) === 'review:contracts,review:correctness,review:spec,review:tests-and-gates')
  check('full run: every reviewer is Opus at high', spec.started.every(o => o.model === 'opus' && o.effort === 'high'))
  check('full run: complete, all four listed as run', spec.r.complete === true && spec.r.reviewers.length === 4 && spec.r.reviewers.every(v => v.ran))
  const plain = await full({})
  check('full run without a specFile: the spec lens is listed as not run', lenses(plain) === 'review:contracts,review:correctness,review:tests-and-gates' && plain.r.reviewers.some(v => v.key === 'spec' && v.ran === false))
  const move = await full({ kind: 'pure-move', moveProof: '/tmp/proof', moveFiles: ['hdr_analyzer_mvp/src/analysis/histogram.rs'] })
  check('pure move: one move-integrity lens', move.r.kind === 'pure-move' && lenses(move) === 'review:move-integrity')
  const g = await run({ base: 'origin/main', files: ['.claude/hooks/rust-check.sh', '.claude/workflows/pre-pr-panel.js'], gatesOnly: true })
  check('gates: the hook path requires rust-check-hook', g.requiredGates.includes('rust-check-hook'))
  for (const file of ['.codex/hooks.json', '.codex/hooks/rust-feedback.py']) {
    const codex = await run({ base: 'origin/main', files: [file], gatesOnly: true })
    check('gates: ' + file + ' requires rust-check-hook', codex.requiredGates.includes('rust-check-hook'))
  }
  check('gates: the panel requires panel-trigger', g.requiredGates.includes('panel-trigger'))
  for (const f of ['tools/display_sim/src/tm_shim.c', 'scripts/build-libplacebo.sh', 'tools/display_sim/build.rs', 'tools/display_sim/Cargo.lock']) {
    const t = await run({ base: 'origin/main', files: [f], gatesOnly: true })
    check(`gates: ${f} requires tool:display_sim`, t.requiredGates.includes('tool:display_sim'))
  }
  for (const f of ['hdr_analyzer_mvp/src/pq_hist_dump.rs', 'hdr_analyzer_mvp/src/pq_hist_dump/mod.rs', 'hdr_analyzer_mvp/tests/pq_hist_dump.rs']) {
    const c = await run({ base: 'origin/main', files: [f], gatesOnly: true })
    check(`gates: ${f} requires cuda-parity and clippy-cuda`, c.requiredGates.includes('cuda-parity') && c.requiredGates.includes('clippy-cuda'))
  }
  for (const f of ['scripts/gpu-parity.sh', 'tools/modal_gpu/parity.py']) {
    const m = await run({ base: 'origin/main', files: [f], gatesOnly: true })
    check(`gates: ${f} requires cuda-parity and tool:modal_gpu`, m.requiredGates.includes('cuda-parity') && m.requiredGates.includes('tool:modal_gpu'))
    check(`${f} is high-risk`, m.highRisk === true)
  }
  const mt = await run({ base: 'origin/main', files: ['tools/modal_gpu/tests/parity_tests.py'], gatesOnly: true })
  check('gates: the Modal tests require tool:modal_gpu only', mt.requiredGates.join() === 'tool:modal_gpu')
  // The L1 gate's highlight case is painted by this generator (WS0.1), so it moves the references.
  const h = await run({ base: 'origin/main', files: ['scripts/corpus/make_highlight_pair.py'], gatesOnly: true })
  check('gates: the highlight generator requires l1-regression', h.requiredGates.includes('l1-regression'))
  check('the highlight generator is high-risk', h.highRisk === true)
  const r = await run({ base: 'origin/main', files: ['scripts/corpus/other.py'], gatesOnly: true })
  check('gates: another corpus script does not require l1-regression', !r.requiredGates.includes('l1-regression'))
  check('another corpus script is not high-risk', r.highRisk === false)
  const o = await run({ base: 'origin/main', files: ['tools/other/src/x.c'], gatesOnly: true })
  check('gates: a C file of another tool does not require tool:display_sim', !o.requiredGates.includes('tool:display_sim'))
  const d = await run({ base: 'origin/main', files: ['docs/CI.md'], gatesOnly: true })
  check('gates: a docs-only diff requires none', d.requiredGates.length === 0)
  if (fails) { console.log(`${fails} pre-pr-panel trigger test(s) failed`); process.exit(1) }
  console.log('all pre-pr-panel trigger tests passed')
})().catch(e => { console.log('FAIL ' + e.message); process.exit(1) })
EOF
