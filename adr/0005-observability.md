# 0005 Record measurements independently of verification

Accepted 2026-12-12

A green exit and a duration cannot distinguish omitted tests, waiting for
a machine, cache maintenance or a slow worker. Summing parallel job times
would overstate elapsed time.

Store a versioned JSON record per invocation in the checkout. Measure wall
time with a monotonic clock. Keep Cargo metadata targets distinct from
artifact events. Count Bun outcomes from complete summaries or JUnit and
track verified corpus names separately. Preserve unknowns for missing
measurements. Use worker-relative spans because the hosts have independent
clocks. Export summaries and trace events from the same record.

This works offline without a telemetry service. Local history consumes disk
and can be discarded. Jobs interrupted before finalization may appear open.
Only the harness and receipt verifier decide coverage. A timing never
authorizes a skip.
