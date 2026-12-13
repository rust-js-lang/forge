# Forge build tool

Forge shortens the path from a compiler edit to a reproducible counterexample.
Rust.js owns the compiler, the test oracle and the portable scheduler. The
Forge CLI drives local development and verifies parallel GitHub Actions runs.
SSH fleet support remains experimental.

## Local project tasks

[Project task graphs](adr/0013-project-tasks.md) let a trusted Git
repository define checks independently of its language, test framework
or CI provider. Resolve a single manifest at the project root. Validate
the entire dependency graph before launching commands. Run ready tasks
up to the project limit, excluding overlapping named resources. A task
runs once per invocation even when shared by several dependents.

[Version 2](adr/0014-resource-budgets.md) adds CPU and RAM reservations.
Resolve the host budget and opt-in Cargo parallelism before execution.
Check the selected graph for feasibility, then admit ready tasks that
fit beside active ones. Hold reservations until the task group exits.
Reports bind capacity and allocation to the run. This is per-invocation
scheduling for trusted commands. The OS and VM owner control isolation.

Grove is the second supported project. Its manifest owns signing and
verification tiers. Forge schedules those commands on the development
host and records their outcomes. Grove owns its own VMs, isolation and
receipts. A Grove workflow may independently use Forge inside a guest.
Those invocations share no state. Neither product requires the other.

With a manifest, build selects the build task. Without one, build profiles
Cargo. A lock in the per-worktree Git directory survives output cleanup.
The run record is saved before best-effort reporting. Console backpressure
cannot delay task deadlines. Each task gets its own process group with
a bounded interruption grace period. Explicitly detached children need
project-owned supervision. A supervisor crash can leave an open record.

The generic engine accepts trusted commands with the caller's access.
It never leases a remote machine. Native build tools own incremental
artifacts. A previous success never skips a required task. The Rust.js
adapter below retains its existing suite, corpus and fleet protocols.

## Execution paths

| Entry point | Build and execution | Successful result |
|---|---|---|
| `forge corpus` | Build once in the working tree, then run the selected corpus cases across local cores. | The requested names passed on this machine. Uncommitted edits are allowed. |
| `forge doctor` | Probe all SSH aliases concurrently without creating a workspace. | Distinct boot sessions, matching platform, Node and Bun, required tools and clean, idle workspaces at probe time. |
| `forge fleet` | Run one job per SSH alias at a clean published revision. Each Mac keeps a dedicated checkout and builds its compiler and native references locally. | The coordinator verified all parts of the full corpus. |
| Forge Actions matrix | Resolve Rust.js main once, reuse a Linux compiler for identical inputs or build once and pass its SHA-256 to the parallel workers and final verifier. | All parts used that binary and covered the corpus. |
| Rust.js checks | The in-tree scheduler serves `check:fast` and `scripts/test.ts`, including the existing parallel Actions jobs. | Each runner validates its own assigned cases. The upstream workflow owns the complete check. |

Cargo schedules each compiler build. Forge distributes independent native
builds, compiler invocations and tests. Rust.js owns checks and mutations.

## Public CI

Fast CLI checks run on main pushes and pull requests. Runtime, build and
integration changes on main also trigger a two-worker corpus matrix. Each
queue finishes the active run and keeps the newest pending head. Manual
runs have a separate queue. Standard Ubuntu runners use read-only repository
permissions and never connect to the Macs. Compiler reuse requires matching
build inputs and platform. Each shard can reuse the native and comparison
outcomes the Rust.js harness validates against its current inputs. Only the
first shard collects inventory using its installed toolchain. Exact outcome
cache hits skip packing because the archive already exists.

## Continuous local feedback

`forge watch` hashes HEAD and Git-reported dirty and untracked names, modes
and contents. Two matching observations start a check. A changed hash at
completion supersedes the result and queues the latest edit. Named cases
restrict the watch to the corpus. Ignored inputs and transient edits can
escape detection.

## Scheduling and evidence

1. Sort the selected names and deal them round-robin across hosts. Hold the
   denominator fixed. A host's core count and timing history can only change
   placement within its share.
2. The Rust.js runner distributes that share among Bun processes. It starts
   with equal counts and uses measured JUnit durations on later runs. Only
   the first global part owns the suite controls. The Rust.js CPU and memory
   budget limits concurrent parts.
3. Compare successful JUnit observations with the assignment. Reject missing,
   repeated, skipped or unexpected cases. A failed process cannot produce
   a passing receipt. Timing data never substitutes for a test result.
4. Fleet repeats the probes before dispatch. Each worker checks its run-scoped
   boot digest and takes an exclusive checkout lock. The coordinator matches
   each response to the probed worker and assignment before saving it.
5. For a fleet sweep, verify revision, run ID, toolchain versions, unique
   part indices and exact case membership. Independently built Mac binaries
   can differ. The Actions matrix additionally requires one pinned digest.

## Performance and monitoring

Inventory counts local files, cases and Cargo targets. A nightly report adds
observed test names at its own revision. Cargo build events distinguish
fresh and rebuilt artifacts. Run records under `target/forge/runs` capture
elapsed time, outcomes and available phase timings. Status reads open
records and pending corpus directories. Bun counts include controls. Verified
corpus counts cover assigned names. Summed job spans measure concurrency
relative to each worker’s pool time. The coordinator measures wall time.

A direct Bun suite or fast check writes one completed record. The CLI owns
the record when it launches the run. Actions receives a step summary.
The CLI can import Rust.js Check job spans and test-shard JUnit counts
without starting a workflow. The dashboard, text reports and traces share
the local history. Imported counts convey no additional coverage guarantee.

The v5 compile cache verifies output bytes and counts hits, misses, bypasses
and damage. Reading excluded scheduling variables disables reuse. Mutable
cache directories stay local.

## Trust and failure

Workers execute trusted repository code. Receipts assume honest workers.
Git checks before and after execution cannot detect transient edits or
different ignored dependencies. Keep worker checkouts exclusive. The corpus
harness retains its native comparisons, snapshot rules and fresh runs for
nondeterministic programs. A corpus pass covers only that scope.

A failed worker fails the sweep. Start a new run to retry. The current CLI
has no persistent queue, cross-host work stealing or remote dirty snapshots.
Physical fleet validation remains open until the Macs are reachable.

See [architecture decisions](adr/README.md), [operations](README.md), [industry comparison](COMPARISON.md) and
[research notes](RESEARCH.md) for details.
