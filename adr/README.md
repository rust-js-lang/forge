# Architecture decisions

[DESIGN.md](../DESIGN.md) describes what runs today. Each record below
explains why a consequential choice was made and what it costs. The first
four records document decisions already in the implementation.

| ID | Accepted | Decision |
|---|---|---|
| [0001](0001-runner.md) | 2026-12-12 | Keep the Rust.js harness authoritative |
| [0002](0002-distribution.md) | 2026-12-12 | Pin host membership and verify receipts |
| [0003](0003-watch.md) | 2026-12-12 | Coalesce local edits by content |
| [0004](0004-cache.md) | 2026-12-12 | Verify cached outputs and bound concurrency |
| [0005](0005-observability.md) | 2026-12-12 | Record measurements independently of verification |
| [0006](0006-native-reports.md) | 2026-12-12 | Keep one run history for Bun and Forge |
| [0007](0007-app-seed.md) | 2026-12-12 | Separate compile keys from app fixture directories |
| [0008](0008-public-actions.md) | 2026-12-12 | Use separate public queues for fast checks and corpus runs |
| [0009](0009-check-import.md) | 2026-12-12 | Read the canonical Rust.js Check run |
| [0010](0010-ci-cache.md) | 2026-12-12 | Reuse unchanged compiler inputs across Rust.js revisions |
| [0011](0011-worker-readiness.md) | 2026-12-12 | Check the whole fleet before dispatch |
| [0012](0012-runner-setup.md) | 2026-12-12 | Reuse hosted runner setup for inventory |
| [0013](0013-project-tasks.md) | 2026-12-13 | Give repositories a local task graph |
| [0014](0014-resource-budgets.md) | 2026-12-13 | Budget CPU and memory for project tasks |

For a new decision, take the next number, give the date and status, and
explain the context, choice, alternatives and consequences. Link it here
and update DESIGN.md in the same change. Preserve the original rationale
when replacing a decision. Mark the old record superseded and link both ways.
