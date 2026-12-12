# 0012 Reuse hosted runner setup for inventory

Accepted 2026-12-12

In [run 48982243041](https://github.com/rust-js-lang/forge/actions/runs/48982243041)
the cached build job spent 20 of 47 seconds on inventory. Cargo metadata
loads the project's pinned toolchain even when compilation is skipped.

Run inventory on shard one after rustup setup. This keeps counts available
without provisioning the toolchain twice on a cache hit. Inventory is now
available later and depends on that shard reaching setup. Running inventory
on every shard would duplicate the same counts.

Skip packing outcomes on an exact archive hit. The key is immutable, so a
new archive would be discarded. A prefix match still seeds and refreshes
the current revision. Every shard still validates inputs and runs its tests.
