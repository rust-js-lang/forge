# 0010 Reuse unchanged compiler inputs across Rust.js revisions

Accepted 2026-12-12. Amends the exact revision cache in [0008](0008-public-actions.md).

A change to test scheduling can leave every compiler source unchanged.
Rebuilding for every new Rust.js commit would still occupy a hosted runner
for minutes before any worker could start.

Hash the Git tree entries named by Rust.js build.rs, Cargo configuration
and vendored sources. Scope the compiler cache to the runner platform. Check
this list when build inputs change. Every run still selects one Rust.js
revision and pins one binary digest for its workers and verifier.

Keep the smaller native and verified outcome stores separately per shard
index and count on main. Use the Rust.js pack and unpack commands. Prior
entries are candidates for the harness to validate. They never replace the
current run's coverage checks. Caches use storage and can be evicted. A cold
worker can rebuild everything it needs.
