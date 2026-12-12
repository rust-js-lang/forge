# 0011 Check the whole fleet before dispatch

Accepted 2026-12-12

A missing worker invalidates a complete corpus sweep. Starting expensive
compilations on the reachable hosts while discovering a bad alias wastes
work. Two aliases can also point at one machine.

Probe every SSH endpoint in parallel before dispatch. Require matching
platform, Node and Bun, available tools and idle, clean workspaces. Hash
the boot session with the run ID to detect duplicate hosts without storing
a persistent machine identifier. Recheck the digest before taking the lock
and bind each receipt to the expected worker, revision, run and part.

This adds one SSH round trip per worker. A probe cannot reserve capacity
or ensure the pinned Rust toolchain will install. Keep the exclusive lock
and final receipt checks. A persistent agent could offer reservations but
would require a service on every Mac. Silently shrinking the fleet would
change the requested assignments and hide availability failures.
