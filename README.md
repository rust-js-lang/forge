# Forge

Forge runs builds and checks for trusted Git projects on macOS and Linux.
It schedules independent commands concurrently, runs shared prerequisites
once and records timings and logs. Cargo and other build tools keep control
of incremental compilation. Rust.js also has a specialized corpus scheduler
and receipt verifier. Grove uses the general project interface.

## Add a project

Install with `cargo install --locked --path .` from this repository.
Ignore `/target/forge/` in your project's .gitignore and commit a regular
file named `forge.json` at its root. For example, a Rust project can use

```json
{
  "version": 1,
  "jobs": 2,
  "tasks": [
    {"name":"format", "argv":["cargo","fmt","--check"], "timeout_seconds":60},
    {"name":"build", "argv":["cargo","build","--locked"], "resources":["cargo"], "timeout_seconds":600},
    {"name":"check", "needs":["format","build"], "argv":["cargo","test","--locked"], "timeout_seconds":300}
  ]
}
```

```sh
forge plan . check
forge build .
forge check .
forge watch .
forge history .
forge json .
```

Plan prints the dependency order without running tasks. With a manifest,
`forge build .` runs the declared build task, and refuses extra arguments.
Without one it retains the Cargo profiler and argument forwarding.
Progress and step summaries are best effort. Keep the task log directory
intact while running checks. Removing it invalidates the run.

Each task runs from the project root with inherited environment, closed stdin and a log
under `target/forge/runs`. Review commands before running them. They have
your host permissions. Forge passes argv directly without shell parsing.
Keep secrets out of arguments and output. Use foreground commands that
wait for all their children. Detached services are unsupported.

Version 1 accepts up to 128 KiB, 1–128 tasks, 1–16 jobs and timeouts of
1–86400 seconds. Optional `grace_seconds` allows 1–120 seconds for shutdown.
Names begin with an ASCII letter followed by letters,
digits, underscores or hyphens, up to 64 characters. Task names must
be unique ignoring case. Optional needs and resources are lists of names.
Tasks sharing a resource run separately. One project invocation holds the
checkout lock, including idle watch time. Resource names are local to that
invocation. A failure stops admission and drains running siblings. On a
timeout or supervisor interruption Forge signals the affected process
groups with INT and by default allows ten seconds before forced termination.
After a crash inspect running tasks and project state before retrying.

Watch runs the check graph on stable edits. Review and restart on manifest
changes. Dirty or watched results are provisional. Changes detected across
a run supersede its result. This observes Git inputs at the boundaries,
without tracking ignored artifacts or transient edits. Verification targets
`verify` and `full` require a clean tree. Every invocation reruns its graph.

## Schedule by CPU and memory

Use a version 2 manifest to budget resources in one Forge invocation.
Version 1 keeps its original jobs and exclusive-resource rules.

```json
{
  "version": 2,
  "jobs": 3,
  "budget": {"cpus": 12, "memory_mib": 24576},
  "tasks": [
    {"name":"format", "argv":["cargo","fmt","--check"], "timeout_seconds":60,
     "reserve":{"cpus":1,"memory_mib":512}},
    {"name":"lint", "argv":["cargo","clippy","--locked"], "timeout_seconds":600,
     "reserve":{"cpus":10,"memory_mib":6144}, "cargo_jobs":true},
    {"name":"check", "needs":["format","lint"], "argv":["cargo","test","--locked"],
     "timeout_seconds":600, "reserve":{"cpus":10,"memory_mib":8192}, "cargo_jobs":true}
  ]
}
```

Run `forge plan . check --resources` to inspect the decision without execution.
CPU slots and MiB are positive integers. Every reservation must fit the
declared budget. The selected graph must also fit the detected host one
task at a time. Ready tasks may overlap only when their combined reservations
fit both dimensions and the jobs and exclusive-resource rules allow it.

Forge uses available CPU parallelism and physical memory, including visible
cgroup v2 memory ceilings under /sys/fs/cgroup on Linux. Leave headroom
for other applications, invisible container limits and additional worktrees.
Reservations are estimates. Forge cannot enforce a memory ceiling or CPU
affinity. A resource snapshot lasts for one invocation, including watch.

Set `cargo_jobs` to true only for tasks that honor `CARGO_BUILD_JOBS`.
Their CPU request can shrink to the host budget or a smaller inherited
positive integer. Forge passes the resulting value only to that command.
Avoid explicit Cargo job overrides. Test threads, other tools and VM CPU
counts have independent controls. Use fixed reservations for them.
Inspect `forge json .` for the recorded schedule. Compare requires the
same detected capacity and allocations.

## Grove on Apple Silicon

From a [Grove](https://github.com/rust-js-lang/grove) checkout, use

```sh
forge check .
forge build .
forge verify .
forge task . vm
forge verify . --full
```

These are alternative scopes. The signed CLI verification needs no VMs.
The last two require staged Grove inputs. See Grove's README for the
fixture, network and guest requirements. Grove runs independently of Forge.

## Rust.js on one machine

Install the [Rust.js development dependencies](https://github.com/rust-js-lang/rust-js/blob/main/DEVELOPMENT.md)
in the sibling Rust.js checkout. Build Forge with a current stable Rust.

```sh
cargo install --locked --path .
forge build ../rust-js
forge corpus ../rust-js
forge corpus ../rust-js adapter_drops.rs
forge watch ../rust-js adapter_drops.rs
forge check ../rust-js --limit=600
forge suite ../rust-js
forge mutations ../rust-js --limit=600
```

The corpus command accepts uncommitted edits. Work in one checkout per
concurrent edit. It holds the upstream machine turn, builds once, and runs
the selected cases in parallel with first-part controls. The other commands
forward arguments to Cargo, check:fast, the full suite and the mutation runner.
The existing Rust.js push check and Actions test matrix also schedule corpus
parts through Forge. A corpus pass covers only the requested corpus scope.

Run `forge watch ../rust-js` for automatic selected checks. Add case filenames
for a tighter corpus loop. The watcher samples Git changes every 600 ms while
idle and runs one foreground check at a time. Stop with Ctrl-C. Use
`forge inputs ../rust-js` to inspect the current input ID. Changes to ignored
dependencies, toolchains and environment variables require restarting the watch.

## Investigate performance

```sh
forge inventory ../rust-js
forge status ../rust-js
forge ci ../rust-js
forge history ../rust-js
forge dashboard ../rust-js
forge report ../rust-js
forge json ../rust-js
forge compare ../rust-js OLD_ID NEW_ID
forge trace ../rust-js RUN_ID > /tmp/forge-trace.json
```

`forge ci ROOT [RUN_ID]` uses authenticated `gh` and Bun to read the
Rust.js Check workflow. It defaults to the latest main run. Active runs
show job states and finished jobs. Finished runs enter history with their
GitHub elapsed time, including queue time. Bun counts cover numbered test
shards only. Other jobs still appear on the timeline. A missing artifact
or a rerun with ambiguous artifacts leaves counts unknown. This read-only
operation never starts a workflow or changes a verdict.

Open the path printed by `forge dashboard` to inspect the last 30 runs
offline. Switch runs, filter by worker or job, and sort the timeline. Run
the command again to refresh the snapshot. The dashboard embeds the local
records, including worker names. Direct Rust.js suites and fast checks
appear in the same history when complete.

Inventory counts Cargo workspace targets, top-level Bun test files and corpus
cases alongside the separate rustc reference inventory. Status shows open
records and closed corpus reports. Interrupted directories may remain.
Rust.js registers tests dynamically. Read executed tests from a run.
Nightly files are included in inventory. Skipped registrations can include
controls repeated by shards. Cargo artifact counts include dependencies.

Pass the nightly `test-times.json` as a second inventory argument to count
distinct file and test name pairs at its revision. Forge also reads
`target/test-times/test-times.json` when present. Names can include skips.
Repeated names within a file count once. `same_head` compares commits only.

```sh
gh run download RUN_ID -R rust-js-lang/rust-js -n test-times -D ../rust-js/target/test-times
forge inventory ../rust-js
```

JSON records expose `totals.bun` and `totals.verified_cases` when measured.
Average concurrency divides summed job spans by elapsed pool time on each
worker. Waiting jobs count as active, so use CPU and lock fields in check
spans to diagnose contention. Cache maintenance is inside corpus test time.

History lists the latest 30 invocations, newest first. Report, JSON and trace
default to the latest ID. The files live under target/forge/runs. Open traces
in Perfetto. Each host has its own time origin. For build durations by crate,
open Cargo's target/cargo-timings/cargo-timing.html after `forge build`.
Artifact events mark completion. Compare equivalent selections, command
arguments, machines and cache states. A missing count means unknown. An open
record can outlive an interrupted process. Mutation runs record wall time and
status, with the detailed phase breakdown in the native console output.

## Experimental SSH support

```sh
forge doctor ../rust-js machine-01 machine-02 machine-03
forge fleet ../rust-js machine-01 machine-02 machine-03
```

Run `doctor` to check connectivity, tools, platform, Node and Bun versions,
duplicate machines and checkout state without starting a build. It reserves
no capacity. `fleet` repeats the checks and stops before dispatch if any
worker fails. A reboot between probe and dispatch requires a fresh run.

Use a clean, trusted revision available from the public origin. Supply one
SSH alias per machine. Each needs key-based login, Git, rustup, Bun and Node
on its non-interactive PATH. Use matching toolchain versions. Each SSH session
owns a dedicated clone under ~/.cache/rust-js-forge, installs locked packages,
builds the compiler incrementally, and builds and compares the native programs
assigned to that host. Compilers are built independently on Macs. No private
GitHub token or listening service is needed. The lock directory prevents two
sessions from changing the same clone. After an interrupted connection inspect
the host before clearing a stale lock. If a clone is incomplete or dirty,
move the source directory aside to preserve edits before retrying.

The coordinator checks the full case membership of every receipt, revision,
run ID, runtime versions and host compiler digests. Hosts are trusted. Reports
are evidence from those hosts, not signed attestations. A failed SSH session
fails the run. Rerun the whole command under a new ID. Receipts remain under
target/forge in the coordinator's Rust.js checkout.

## GitHub Actions

Forge uses standard GitHub-hosted Ubuntu runners with read-only repository
permissions. [GitHub covers standard runner compute on public repositories](https://docs.github.com/en/billing/concepts/product-billing/github-actions).
Artifact and cache storage have separate limits.

| Event | Work |
|---|---|
| Main push or pull request | Formatting, Clippy, CLI tests and documentation checks |
| Main change to runtime, build inputs or the corpus workflow | Also run two corpus workers in a separate queue |
| Manual dispatch | Run a separate matrix with 2, 4 or 9 workers |

Push normally. No local command waits for Actions. Each queue finishes its
current run and keeps only the newest waiting revision. Replaced pending
commits have no individual verdict. A later push can contain their changes.
The [concurrency rule](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)
applies separately to each ref and workflow. Dispatches have their own group.

The integration resolves Rust.js main once and caches its debug compiler
by tracked compiler inputs and runner platform. Test-only changes can reuse
the same compiler. Workers restore their own bounded Rust.js outcome stores
and check the shared SHA-256. The first worker prints the inventory. Each
worker builds missing native references for its own cases and reports results.
An exact archive hit skips repacking. All workers still run the harness. The final
job verifies the receipts and uploads a dashboard in `verified-profile`.
Use the fast checks for quick feedback and let a full run finish.

```sh
gh run list --workflow checks.yml
gh run list --workflow forge.yml
gh workflow run forge.yml -f parts=4
```

To drive another CI system, use the same protocol. Pass a unique run ID and
one clean checkout per worker. Quotes around COMMIT and RUN are essential.

```sh
forge plan ../rust-js 2
forge worker ../rust-js "$COMMIT" "$RUN" 1/2 one.json
forge worker ../rust-js "$COMMIT" "$RUN" 2/2 two.json
forge verify ../rust-js "$COMMIT" "$RUN" 2 one.json two.json
```

Use FORGE_BINARY_SHA256 only when a trusted build job has installed the
corresponding target/debug/rust-js binary on every worker. The older
`forge run ROOT COMMIT I/N` runs a single Bun process without a receipt.

## Development

CLI integration tests use Git, Bun and Node.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

See [design](DESIGN.md), [decision history](adr/README.md) and [industry comparison](COMPARISON.md).
