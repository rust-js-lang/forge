# Forge

Forge distributes Rust.js compiler verification across developer machines.
The first version plans corpus shards and runs one shard locally. Placement
is manual. See [DESIGN.md](DESIGN.md) for the continuous verification engine.

## Try it

Use Rust with edition 2024 support, Git and Bun. Each worker needs an exclusive,
clean checkout of the same trusted Rust.js revision, with the pinned toolchain,
Node, Bun and project dependencies provisioned as for the upstream corpus test.

```sh
cargo build --release
./target/release/forge plan ../rust-js 9
```

The table lists the full commit, part and expected Rust case count. Copy the
commit from the plan to each worker. For example, run the first row with:

```sh
./target/release/forge run ../rust-js "$COMMIT" 1/9
```

Set COMMIT to the full Git object ID from the plan before running. Use the other rows on
the other workers. Use the same denominator throughout. Rust.js owns case
selection and extra first-part tests. Forge clears inherited BLESS and
RUST_JS_* variables before setting RUST_JS_CASES and launching
`bun test test/corpus.test.ts`. Use a clean environment. Ignored files,
dependencies and toolchain versions are outside the Git checks.

An exit status of zero covers only that invocation. There is no fleet-wide
verdict yet. Keep running the normal upstream checks.

## Develop

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests create temporary Git repositories and run a small Bun fixture. They
do not compile Rust.js or contact the fleet.
