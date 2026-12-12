# 0009 Read the canonical Rust.js Check run

Accepted 2026-12-12

Replaying a Rust.js push in a separate workflow would consume runners and
obscure which run decided the result. The existing Check workflow publishes
job timings and JUnit artifacts for its numbered suite shards.

Use the GitHub CLI to read the existing run. Keep completed job spans
relative to workflow creation. Count test outcomes only in complete reports
from the numbered shards on the first attempt. Repeated attempts can mix
artifacts. Missing reports and ambiguous counts stay unknown. Show the
GitHub verdict as supplied and store completed runs by run ID and attempt.

This works with historical checks without a new service or extra job. It
requires read access and retained artifacts. Job times include setup.
Repeated control registrations can increase skip totals across workers.
