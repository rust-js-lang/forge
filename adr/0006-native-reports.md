# 0006 Keep one run history for Bun and Forge

Accepted 2026-12-12

Most Rust.js work starts in a native check, a push hook or an Actions
shard. Recording only CLI invocations would hide most of the workload.
Requiring the private CLI on public runners would complicate contributions.

A direct check or suite writes a completed schema 1 record. A CLI invocation
creates an open record and accepts a child profile instead. The outermost
owner writes the final record and step summary. The dashboard renders a
local snapshot with no network requests. JSON remains the source for reports,
traces and automation.

Native commands can end before a record is written. An interrupted CLI
command can leave an open record. Missing measurements never mean zero.
Readers must accept both producers and show the revision of any historical
test inventory. Keep worker names and diagnostic data local unless publishing
a trusted CI artifact.
