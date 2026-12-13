# 0014 Budget CPU and memory for project tasks

Accepted 2026-12-13

A jobs count treats a shell probe and a compiler as equally expensive.
Exclusive resource names serialize conflicting tasks but cannot describe
how several independent tasks share memory. Hard-coding Grove hardware
in Forge would make that policy apply to unrelated projects.

Version 2 adds explicit project ceilings and per-task reservations. Keep
version 1 behavior. Validate the entire graph against declared capacity,
then check selected tasks against the host. Keep scanning ready tasks when
an earlier one needs more room. Only tasks that opt in to Cargo parallelism
may shrink their CPU request. Preserve a stricter positive user setting.

Record effective reservations for reproducibility. Fail closed on invalid
input or unavailable required capacity. The model depends on accurate
estimates, ignores competing invocations and does not police task behavior.
Resource enforcement and guest ownership remain separate responsibilities.
