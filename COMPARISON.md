# Forge versus industry alternatives for Rust.js

## Current assessment

The original scorecard below is a baseline at 28a17be. The second review
covers [Forge a6b24c5](https://github.com/rust-js-lang/forge/tree/a6b24c5)
with the matching local Rust.js runner. These are engineering estimates of
fit. The physical Macs still need an end-to-end trial.

| Criterion | Original | Updated | Evidence and remaining work |
|---|---:|---:|---|
| Cargo and Bun semantics | 5 | 5 | Rust.js still runs the corpus and native comparisons. |
| Mac dispatch | 1 | 3 | SSH fan-out and error propagation pass fixture tests. The fleet is offline. |
| Duration and speed balancing | 1 | 3 | JUnit history balances within hosts. Cross-host assignment is fixed. |
| Detect stale or incomplete results | 1 | 4 | The verifier checks exact membership, revision, run and toolchains. Workers are trusted. |
| Share build outputs | 1 | 2 | The matrix pins one compiler digest. Mac builds stay local. |
| Uncommitted edits | 1 | 4 | Local watch coalesces saves and detects superseded work. |
| Diagnose failures | 1 | 3 | JSON runs, worker spans, counts and traces are available. Failed workers have limited telemetry. |
| Distributed setup | 3 | 3 | Each worker requires SSH, matching tools and a clean clone. |
| **Weighted fit** | **38/100** | **71/100** | Same weights as the original review. |

A one-point lead over the highest-rated alternative is too small to establish
a winner. See the [current architecture](DESIGN.md) and [decisions](adr/README.md).

## Original review

This review covers [Forge at 28a17be](https://github.com/rust-js-lang/forge/blob/28a17be/src/main.rs) and [Rust.js at 2c307256b](https://github.com/rust-js-lang/rust-js/blob/2c307256b/test/corpus.test.ts). The workload is one developer and several agents sharing nine heterogeneous Apple Silicon minis. Scores are engineering judgments about fit. No head-to-head speed or cost measurements are available.

## Scorecard

A **5** means a direct fit, **4** needs configuration, **3** needs a bounded adapter, **2** requires substantial custom work, and **1** means absent in the evaluated setup. For adoption, 5 means least work to get distributed results. Each option gets credit for the Rust.js harness it can invoke. Generic infrastructure gets credit only at the granularity it actually sees.

| Criterion | Weight | Forge at 28a17be | Actions | Buildkite | Bazel + NativeLink | Bazel + BuildBuddy | Forge goal¹ |
|---|---:|---:|---:|---:|---:|---:|---:|
| Keep existing Cargo + Bun corpus semantics | 20% | 5 | 5 | 5 | 2 | 2 | 5 |
| Dispatch across the nine Macs | 15% | 1 | 4 | 4 | 5 | 5 | 5 |
| Balance individual cases by duration and host speed | 15% | 1 | 2 | 2 | 3 | 3 | 5 |
| Detect incomplete or stale fleet results | 15% | 1 | 3 | 3 | 3 | 3 | 5 |
| Share build outputs across branches and machines | 10% | 1 | 2 | 2 | 5 | 5 | 4 |
| Give feedback on uncommitted edits | 10% | 1 | 1 | 1 | 4 | 4 | 5 |
| Diagnose failures across machines | 10% | 1 | 4 | 5 | 3 | 5 | 4 |
| Ease of adopting a distributed setup | 5% | 3 | 5 | 4 | 1 | 1 | 1 |
| **Weighted fit out of 100** | **100%** | **38** | **66** | **67** | **66** | **70** | **—** |

¹ The goal column sets acceptance goals. It receives no overall score because those capabilities have yet to be demonstrated. Weighted fit is the sum of each percentage weight times its rating divided by five. A one-point change in harness compatibility moves the total by four points, the entire gap between Actions and BuildBuddy. Treat the leading options as close.

## What explains the ratings

### Forge at 28a17be

The CLI delegates to the [upstream part selector](https://github.com/rust-js-lang/rust-js/blob/2c307256b/test/support.ts#L1093-L1108). At the reviewed revision, 3,228 files divide into six groups of 359 and three of 358. The first part also owns suite-wide checks. Equal counts can hide large differences in execution time.

Forge checks the clean Git revision before and after a successful part. It cannot detect an omitted part, a transient edit, mismatched local dependencies or two reports for the same part. It prints expected counts without observing actual case membership. A zero exit status therefore applies to one process only. The current tests exercise a Bun fixture. A full nine-Mac run remains unverified.

### GitHub Actions with self-hosted Macs

[Runner labels and groups](https://docs.github.com/en/actions/how-tos/manage-runners/self-hosted-runners/use-in-a-workflow) can route jobs to the minis. A [matrix](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#jobsjob_idstrategyfail-fast) can run the nine existing parts with fail-fast disabled to collect every outcome. Pin separate host labels for a controlled benchmark. A generic shared label allows a free Mac to take another job.

This is the lowest-effort baseline assuming the team can register trusted runners. A matrix detects failed jobs. Detecting a missing case inside a passing job still requires evidence from Rust.js. Restrict the experiment to trusted internal revisions on dedicated workers, especially because the compiler repository is public.

### Buildkite Pipelines with Test Engine

[Self-hosted macOS agents](https://buildkite.com/docs/agent/self-hosted/install/macos) can run the same Bun commands. [Test Engine](https://buildkite.com/docs/pipelines/configure/tests) adds test history and analysis once results are uploaded. Its [splitter's supported runner list](https://buildkite.com/docs/pipelines/configure/tests/bktec/installing-and-using-the-client) omits Bun. Budget for result conversion and a Rust.js-aware splitter. Choose this route if test history and investigating flaky outcomes are the biggest operational costs.

### Bazel with NativeLink or BuildBuddy

Both get full dispatch and cache credit at the **declared action** level. A single Bun invocation hides thousands of cases. To earn those scores the team must expose independent actions and declare the pinned rustc-dev installation, sysroot, Bun, Node, fixtures, snapshots and native execution inputs. [Bazel's remote execution guidance](https://docs.bazel.build/versions/main/remote-execution-rules.html) explains why implicit local state matters. Simply wrapping the existing script would improve adoption effort but reduce useful cache granularity.

[NativeLink](https://docs.nativelink.com/remote-execution) supplies scheduling, workers and cache-backed execution. The existing fleet experience makes it the first backend to prototype if duplicate compilation dominates. Verify [Darwin toolchain compatibility](https://docs.nativelink.com/remote-execution/toolchains-and-hermeticity) against the actual Rust.js compiler before migrating.

[BuildBuddy](https://www.buildbuddy.io/docs/quickstart/) adds integrated invocation results and a UI. Its [remote runners](https://www.buildbuddy.io/docs/remote-runner-introduction/) support persistent environments on self-hosted Macs. That explains its lead in diagnostics. Neither backend automatically knows whether a particular native comparison was required, skipped or safe to reuse. The score assumes a working Bazel port, whose cost is the main reason to defer it.

## Rust tools worth combining with Forge

These components solve narrower problems. Rating them as entire fleet coordinators would obscure their value.

| Component | Relevant capability | Fit | Boundary |
|---|---|---:|---|
| [sccache](https://github.com/mozilla/sccache/blob/main/docs/Rust.md) | Reuse eligible Cargo dependency builds | 4/5 | Incrementally compiled crates bypass caching when incremental mode is allowed. Measure warm workspace rebuilds separately. |
| [cargo-nextest](https://www.nexte.st/docs/ci-features/archiving/) | Build Rust test binaries once and distribute archives | 4/5 | Useful for Cargo tests. The corpus runs through Bun and requires its own partitioning. |
| [Rust.js test map](https://github.com/rust-js-lang/rust-js/blob/2c307256b/scripts/testMapEdges.ts) | Prioritize cases affected by a compiler edit | 5/5 | Use it for ordering. Missing edges must fall back to broader verification. |

## Priorities at the original review

1. **Prove coverage.** Emit the actual case names and outcomes from the harness. Bind each receipt to the plan, source tree, compiler binary, runtime versions, test modes and attempt. Reject missing, duplicate and stale parts. Verify the first-part checks separately. Test this by submitting nine successful receipts with one repeated and one missing.
2. **Reduce the slowest worker's time.** Measure per-case duration and startup cost. Compare static parts with small named batches pulled by available workers. Keep the same required manifest. Preserve nondeterministic reruns and the native oracle rules.
3. **Make edits cheap.** Capture immutable dirty snapshots and prioritize likely failures. Prototype owned-program replay only for emitter changes, checking bytes and diagnostics against clean builds. Keep replay advisory until it passes differential checks.

## How to decide whether to keep investing

Run the upstream single-machine harness, the Actions matrix and Forge on identical trusted revisions. Compare 1, 3 and 9 Macs, cold and warm starts, a seeded regression, a lowering edit, an emitter edit and two concurrent branches. Alternate run order. Record queue delay, first reproducible failure, last required result, CPU-seconds, bytes transferred and developer maintenance time. Report medians and p95 with sample counts.

**Proposed decision rule.** Require agreement with clean upstream outcomes and zero false passes under injected worker loss, stale reports and duplicate reports. Then require at least a 25% reduction in p95 time to first failure or full verification versus the matrix, with no material regression in the other measure. If Forge misses that threshold, keep the receipt validator and use an existing scheduler. Revisit Bazel only if traces show repeated build work dominates.
