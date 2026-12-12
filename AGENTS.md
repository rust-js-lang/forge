# Working on Forge

Rust.js is the primary workload. Keep its existing verification semantics
and its public checks usable independently of the private CLI.

## Architecture documentation

Review [DESIGN.md](DESIGN.md) against the implementation when changing Forge
or its Rust.js integration. Update the current architecture in the same change
whenever execution, data flow, trust boundaries or operational limits change.
Keep it short. Put usage examples in [README.md](README.md) and measurements
with their workloads and cache conditions in [RESEARCH.md](RESEARCH.md).

Record consequential choices in [adr/](adr/README.md). Explain the motivating
problem, alternatives, decision and cost. Add the next numbered record to the
index. Preserve earlier reasoning and link superseded records to replacements.
Keep current behavior in DESIGN.md and historical rationale in the ADRs.

## Verification

Run Cargo formatting, Clippy and tests as described in README.md. Check changed
Rust.js behavior against the real harness where possible. Report the scope
of each result. SSH fixtures exercise coordination. Physical fleet speedups
require measured runs on the machines.
