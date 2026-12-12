# 0007 Decouple direct compiler reuse from fixture locations

Accepted 2026-12-12

Each fast check builds an app fixture directory with its PID in the path.
Including that path in every compiler key invalidates unrelated corpus
work on every check. A regression test reproduced two compiles where one
was needed.

Version 5 excludes the fixture location, job counts and run timing counter
from direct compiler keys. Keep the compiler dependency record check for
programs that read those variables. Rebuild old entries once so an absent
variable read before the change cannot reuse old bytes.

This extends [0004](0004-cache.md). The change does not make Cargo builds
or application fixtures interchangeable.
