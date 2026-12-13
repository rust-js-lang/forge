# 0013 Give repositories a local task graph

Accepted 2026-12-13

Grove is the second project. It builds with Cargo, signs an Apple executable
and runs Python harnesses. Routing every project through Rust.js's Bun scripts
would couple unrelated repositories. A Grove-specific branch in the CLI
would repeat that problem for the next project.

A trusted Git project can declare a versioned forge.json with argv commands,
deadlines, dependencies and exclusive resource names. Validate the whole
graph before execution. Schedule the requested closure once, with bounded
parallelism and a checkout lock. The project owns command semantics and
cleanup. Preserve Cargo build forwarding in repositories without a manifest. Explicit Rust.js receipt verification always uses its own protocol.

Run native tools directly so their own incremental build mechanisms work.
Do not infer a pass from earlier runs. Task logs and spans are local evidence.
Verification requires a clean stable checkout. Watch is provisional and
stops on manifest change. Remote dispatch and isolated execution remain
the responsibility of the CI provider.
