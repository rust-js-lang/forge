# 0001 Keep the Rust.js harness authoritative

Accepted 2026-12-12

Rust.js tests check generated JavaScript against native behavior, snapshots
and special directives. A second runner would need to reproduce each rule
and would make public CI depend on a private tool.

Keep the portable scheduler and corpus oracle in Rust.js. Forge coordinates
invocations, passes selections and verifies their coverage. Cargo owns the
compiler build graph. Splitting individual rustc invocations between hosts
would require transporting the compiler environment and intermediate outputs.

This lets contributors run the same checks without Forge. A change to the
worker protocol can require coordinated releases in both repositories.
