# Forge — continuous verification for Rust.js

Forge serves one compiler and its developers. The MacBook submits edits and reads
results. Nine heterogeneous Apple Silicon minis keep the expensive state warm.
A developer waiting for a counterexample gets priority over a background sweep.

## What counts as success

Measure the interval from the last edit to the first reproducible failure and to
the last required verdict. Report p50 and p95 separately for cold starts, warm
edits and concurrent branches. An incomplete run must never look green.

Start with the corpus. At Rust.js revision `2c307256b` it contains 3,228 Rust
files. The existing harness knows how to compare native execution with Bun and
Node, check generated snapshots and handle expected failures, ignored cases,
wasm32 references and nondeterminism. Keep that knowledge in Rust.js.
A corpus pass alone says nothing about the rest of check:fast or CI.

## From an edit to evidence

1. Capture an immutable source tree. Initially accept a clean Git commit in
   dedicated worker checkouts. Later capture tracked edits, deletions, modes,
   symlinks and eligible untracked sources in a content-addressed tree. Exclude
   ignored build outputs and secrets. Reconcile watcher events with a scan.
2. Attach a request to that tree. Resolve the toolchain, lockfiles, compiler
   options, target, test modes and runtime versions. Each request retains its
   own required checks even when two requests share work.
3. Build the compiler incrementally on a preferred host. Start independent
   native reference work concurrently. Initially let each machine's harness
   build locally. Before distributing a binary, verify its digest, rustc-dev
   dynamic libraries, sysroot, target and host compatibility.
4. Use scripts/testMapEdges.ts and observed coverage to prioritize likely
   failures. Fall back to broad execution when uncertain. Selection changes
   feedback order only. A full sweep still owes every required case.
5. Stream the first failure with its reproducer, input digests, native and JS
   observations, logs and worker identity. Continue collecting required results.
   Keep superseded runs separate from the active edit.

## The first executable boundary

A coordinator enumerates test/corpus/*.rs and plans N nonempty parts for one
full Git object ID. Each worker runs exactly one numbered part using the
existing test/support.ts caseShard contract and test/corpus.test.ts.
Rust.js sorts names and deals them round-robin. Its firstPart tests belong
to part one only. Keep N fixed through retries. Never split an existing plan
by changing its denominator. A worker checks the revision and clean working
tree before and after execution. These checks cannot detect a transient edit,
so workers need exclusive checkouts. Local dependencies must be provisioned.

The original plan and run commands remain available. The corpus worker now
uses the upstream Forge scheduler and fresh JUnit files. The coordinator
checks actual case membership against its own sorted plan. GitHub Actions
shares a compiler by SHA-256. SSH workers use independent builds, which may
differ by absolute paths. A receipt carries the binary digest and versions
of Rust, Node and Bun. The fleet runs one SSH job per alias. The durable
scheduler and automatic retries below are future work.

## Scheduling across nine machines

Use one coordinator with a durable SQLite journal and outbound authenticated
workers. Each worker advertises measured memory headroom, CPU budget, disk
space, toolchain identity, resident checkouts and artifact digests. Give
interactive work a reserved share and age queued sweeps to prevent starvation.
Compare predicted finish times including queueing, transfer and cold startup.
Coalesce identical in-flight work. Cancel only after the last consumer leaves.

Lease work with a run ID, part ID, attempt number and expiry. A disconnected
worker can finish late. Accept only the current attempt in one transaction.
On restart reconstruct pending work from the journal. Preserve failures across
retries and report inconsistent outcomes. Workers accept typed operations on
trusted project snapshots. No arbitrary command endpoint. Keep GitHub credentials
and agent sessions outside test processes.

Measure startup cost before increasing part count. Move from static parts to
pull-based batches once the receipts protocol is sound. For explicit lists,
use the harness's named-case support and account for firstPart exactly once.
Record the actual executed names and compare their union with the manifest.
Retain the upstream per-host resource limits and lease accounting.

## Reuse and its limits

- Keep Cargo incremental state local to one owner. A content store distributes
  immutable sources, binaries and logs by digest. Prefer local hits, then peers.
- Separate the native reference key from the Rust.js compiler key. Include
  transitive inputs, rustc version, target, flags and observable environment.
  Respect test/native-outcomes.ts and rerun nondeterministic programs.
- Keep the existing JS compilation cache rules in test/compiles.ts. A file
  digest alone cannot stand for the compiler, dependencies or invocation.
- Experiment with replaying a versioned rust-js-program value at the boundary
  between rust-js-lower and rust-js-emit (ADR 1181). Capture every emitter
  input, including paths, source maps and formatting configuration. Compare
  output bytes and diagnostics with clean full compilations. Until equivalent,
  replay is advisory. Never skip required rustc checks.
- Run mutation jobs in isolated incremental directories. Preserve the source,
  rebuilt-binary and independent clean-build checks in scripts/mutant-builds.ts.
  Spare capacity goes to differential generation and counterexample reduction.

Sample clean rebuilds on a second machine. Quarantine mismatched results and
invalidate downstream consumers. Never cache a timeout as a compiler verdict.

## Experiments and rollout

Replay the same revisions on 1, 3 and 9 minis. Include emitter-only, lowering,
runtime and test-only edits plus two simultaneous branches. Measure first
failure, total wall time, CPU-seconds, bytes transferred, startup cost, idle
tail, memory pressure and retries. Compare outcomes to a clean upstream run
including an intentionally failing case. Lose a worker mid-run and replay a
late receipt. Require zero unexplained differences before relying on reuse.

Ship in order: local planner and worker, receipts and recovery, automatic
dispatch, immutable dirty snapshots, continuous feedback, then compiler replay
and mutation scheduling. Keep the existing Rust.js workflow usable throughout.
