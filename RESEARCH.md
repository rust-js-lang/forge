# What Forge can learn from four local projects

Reviewed on 2026-12-12. Links point to the revisions inspected. These are design comparisons, with no performance claims about running the other tools. The implementation uses Rust.js code and tests. It does not import another compiler or require another daemon.

| Project | Useful idea | Rust.js implementation | What would invalidate it |
|---|---|---|---|
| [Takt](https://github.com/crmne/takt/blob/dd6c69e59c78f81dfb2004ab7c21de166eec8835/internal/sched/fit.go#L13-L35) | Use the same capacity decision to place work and explain delays | Bound concurrent case processes by the existing Rust.js CPU and memory budget. Keep the assigned cases fixed. | A worker silently drops work when the limit falls or spawns more jobs than the budget allows. |
| [Kache](https://github.com/kunobi-ninja/kache/blob/e18a7c30bfdb2bf039a2fce6cb9291c6d6b4e632/crates/kache-protocol/src/events.rs#L7-L38) | Distinguish an eligible miss from an intentional bypass | Count JS compile hits, misses, bypasses and damaged entries per Bun process. Merge the counters once per run. | A forced fresh comparison is reported as a hit or timing the run changes reuse. |
| [0xtlt/forge](https://github.com/0xtlt/forge/blob/ef93684d34c9cb1ffb52258dbc51598bd16caf7d/crates/forge-tool/src/store.rs#L1165-L1198) | Verify bytes before publishing outputs | Bind the ordered output names, bytes, recorded inputs and output streams into one checksum. Remove a damaged local entry from consideration and compile again. | Same-length corruption is restored or a file is written before all outputs validate. |
| [Blaze](https://github.com/indexable-inc/blaze/blob/348e522b2e50975c680d04c79da12a027c12cb7c/crates/blaze-engine/src/finish_scale_sim.rs#L1-L24) | Verify incremental behavior against a reference algorithm at realistic scale | Replay 3,228 synthetic names through cold and partial histories on 1, 3 and 9 unequal workers. Compare every assignment to an independent sorted oracle. | A stale or missing timing changes the global set of cases. |

## Why these boundaries matter

Takt's [warm placement](https://github.com/crmne/takt/blob/dd6c69e59c78f81dfb2004ab7c21de166eec8835/internal/sched/warm.go#L9-L36) considers whether starting a cold environment takes longer than waiting. For Rust.js, use warm native outcomes and Cargo targets on the same Mac. A focused edit can be cheaper locally than an SSH round trip and cold install. Measure startup and queue delay separately before dispatching such edits automatically.

Kache's [key version history](https://github.com/kunobi-ninja/kache/blob/e18a7c30bfdb2bf039a2fce6cb9291c6d6b4e632/src/cache_key.rs#L16-L40) records failures caused by missing inputs and path differences. A source program can observe paths, environments and diagnostics. Keep those inputs in the key. The Rust.js compiler records environment reads via dep-info. Reject an entry if the program reads an excluded scheduling variable. Change the cache version whenever the trust boundary changes.

The [0xtlt store](https://github.com/0xtlt/forge/blob/ef93684d34c9cb1ffb52258dbc51598bd16caf7d/crates/forge-tool/src/store.rs#L1-L28) separates blobs from manifests and supports copy-on-write. Rust.js already has bounded per-checkout output entries. Validate those entries first. A checksum can detect damaged storage but cannot authenticate an untrusted writer. Sharing mutable Cargo targets between developers would risk stale outputs and lock contention.

Blaze's [last-answer model](https://github.com/indexable-inc/blaze/blob/348e522b2e50975c680d04c79da12a027c12cb7c/crates/blaze-engine/src/last.rs#L1-L23) can stop propagation when output bytes stay equal. The equivalent boundary already exists in Rust.js in test/verified-runs.ts. Rerun the changed compiler, then reuse an eligible comparison only when generated JS, the native observation, runtime inputs and harness still agree. Never treat a coverage trace as proof that a compiler edit cannot affect another program.

## Observed cache behavior on the development Mac

The fast check at Rust.js 97b005dc3 verified 3,228 cases and reported
9,420 eligible misses, zero hits and 121 bypasses. Its app fixture path
contains the process ID. Changing only this path reproduced a second
compile. In a focused v5 replay of 16 cases with changed fixture paths and
job allocations, the first run had 15 hits and 49 misses. The second had
63 hits, one miss and eight bypasses. Both ran 30 tests including controls.
This is evidence of reuse in the sample. It does not measure a fleet speedup.

## Full local runs at Rust.js a2ccd87cb

On 2026-12-12 the 14-core development Mac ran `forge build .`, then
`forge corpus .` twice with no intervening edits. The standalone build took
0.461 s with 212 fresh Cargo artifacts. The two sweeps used the same compiler
and verified identical names. Native outcomes were already populated.

| Sweep | Elapsed | JS hits | Eligible misses | Bypasses | Cases | Controls |
|---|---:|---:|---:|---:|---:|---:|
| First CLI sweep | 181.902 s | 0 | 9,420 | 151 | 3,228 | 14 |
| Immediate repeat | 14.897 s | 9,274 | 146 | 147 | 3,228 | 14 |

The repeat reused 98.45% of eligible compiles and was 12.2× faster
than the first sweep. The 350 skipped registrations were the 14 controls on the
other 25 parts. One pair measures warm reuse on this machine. It cannot
isolate scheduling effects or predict speedups on the fleet.

A second pair of installed CLI runs in an isolated checkout at the same
revision took 176.280 s and 14.066 s (12.5×). Both had 212 fresh Cargo
artifacts and populated native outcomes. The first had zero JS hits and the
repeat had 9,275 of 9,420 eligible compiles. Both verified 3,228 cases and
14 controls with zero damaged entries. This pair excludes the earlier setup
run whose shell wrapper failed to export a receipt.

In the normal checkout an incremental build took 0.403 s with all 212
artifacts fresh. Two `forge corpus . adapter_drops.rs` commands took 6.465 s
and 4.237 s, including 14 controls each. On the repeat the case took 0.165 s
and compile cache maintenance took 1.964 s. This setup cost matters more
for a single case than for the full corpus.

The separate push check took 380.922 s across 506 jobs. It ran 8,496 Bun
tests, reported 604 skipped registrations and verified 3,228 cases. Its
v5 store was cold. The fast check and focused corpus runner have different
environments and did not share compiler entries in this sample.

## Clean MacBook suites at Rust.js a2ccd87cb

On 2026-12-12 the 14-core MacBook ran each command once, sequentially,
in separate clones with empty `target/` and `.cache/` directories. Timing
started after `bun install --frozen-lockfile`. The toolchain, browsers and
dependency downloads were already available. Elapsed time includes setup.

| Command | Files | Passed | Build | Tests | Elapsed |
|---|---:|---:|---:|---:|---:|
| `forge suite .` | 476 | 8,496 | 62.650 s | 555.592 s | 619.406 s |
| `forge suite . --nightly` | 509 | 9,798 | 57.133 s | 765.384 s | 823.694 s |

Both runs verified 3,228 corpus cases and reported zero failures, 800
skipped registrations and zero hits across 9,420 eligible JS compiles.
The expanded suite includes the 33 nightly-only files. Separate mutation
campaigns and external compatibility jobs are outside these timings.

## Experiments to run next

Measure the per-host cost of native compilation, JS compilation and JS execution independently. Share immutable compiler artifacts between compatible machines only after checking the toolchain and library closure. Test changing a fixture and restoring its bytes, warming one branch and requesting a sibling, killing a worker and corrupting a cache entry mid-run. Compare against a clean compiler for every scenario.

## Public Actions validation on 2026-12-12

The [Rust.js Check workflow](https://github.com/rust-js-lang/rust-js/actions/runs/48979227395)
at a2ccd87cb passed in 17 min 28 s including queue time. Its six test shards
reported 8,495 passing Bun tests. Comparing the individual cases in all 84
JUnit files to local per-file counts explained the one-test difference.
Linux skipped the [macOS memory-limit test](https://github.com/rust-js-lang/rust-js/blob/a2ccd87cb/test/child.test.ts#L315).

The separate [Forge integration](https://github.com/rust-js-lang/forge/actions/runs/48979619279)
at baaebb2 used the same Rust.js revision on standard Ubuntu runners. The
shared build job took 325 s. Two workers used four slots each and ran
1,614 cases each in 335.6 s and 332.2 s of test time. Their jobs overlapped.
Both receipts used one compiler digest. The verifier and an independent
local replay of the receipts confirmed 3,228 distinct assigned cases and
14 controls. The build and two outcome caches were saved.

The [first cached run](https://github.com/rust-js-lang/forge/actions/runs/48982243041)
at ce893c7 restored the compiler in about one second and completed the
build job in 47 s. The shards restored 1,591 and 1,580 native outcomes
respectively. Their test phases took 222.6 s and 183.6 s. Both started at
the same time and the verifier accepted all 3,228 cases. JS compile caches
were local to each ephemeral runner and recorded zero hits.

The [next matrix](https://github.com/rust-js-lang/forge/actions/runs/48982490052)
at 8ba7033 waited for the active run to finish. The cached build job took
37 s. Only shard one collected inventory and both skipped repacking exact
hits. The two test phases took 247.7 s and 227.2 s. All 3,228 cases passed.
From build start through verification the two cached runs took 343 s and
365 s respectively, excluding pending time. The shorter build and skipped
steps did not yield a faster overall run in this pair.

The [superseded matrix](https://github.com/rust-js-lang/forge/actions/runs/48979127416)
allocated zero jobs. The [active matrix](https://github.com/rust-js-lang/forge/actions/runs/48978796588)
finished successfully while the latest head waited. The manual matrix
ran separately. These are hosted Linux observations. The Mac fleet still
requires a run on reachable machines.
