# 0008 Use separate public queues for fast checks and corpus runs

Accepted 2026-12-12

A run canceled near the end has consumed almost all of its runner time
without verifying a revision. Running every intermediate revision to
completion can build a backlog. Waiting for either approach locally would
put hosted scheduling on the developer's push path.

Forge is public. Run fast checks on standard GitHub-hosted Ubuntu runners
for pull requests and main pushes. Run the full two-worker Rust.js corpus
on main pushes touching Forge runtime or integration inputs. Use a separate
concurrency group per workflow and ref. Keep manual measurements separate
from automatic runs. Each group finishes its active run and retains the
newest pending head. A superseded head has no independent verdict.

One build job resolves Rust.js main once. Restore only that revision's
compiler on the same runner platform, or build once. Pin the artifact digest
for all workers. Keep the per-worker jobs independent on failure. Upload
short-lived reports. No public job has SSH access to the Macs or write
permission to the repository.

Full matrices have setup costs. Two automatic workers limit contention
with Rust.js CI. Operators can request four or nine for a timed experiment.
Rust.js already batches its main checks, so Forge does not dispatch another
matrix on every upstream push. Rerun manually when verifying a specific
intermediate Forge revision is necessary.
