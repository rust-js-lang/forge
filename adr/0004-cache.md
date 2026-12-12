# 0004 Verify cached outputs and bound concurrency

Accepted 2026-12-12

A tool invocation ID caused repeated misses across launches. A same-size
change to a stored file could escape length checks. On a small Mac the
number of cores alone overstates the safe number of test processes.

Use the Rust.js v4 compile cache. Validate the output checksum before
restoring files. Exclude volatile scheduling metadata from the key and
decline reuse when dep-info shows the program reads an excluded variable.
Limit the active pool by the harness memory estimate and keep one slot.

Cold entries pay for hashing and version changes require repopulation.
A checksum does not authenticate writers. Keep mutable caches local.
[Research notes](../RESEARCH.md) cover the alternatives and experiments.
