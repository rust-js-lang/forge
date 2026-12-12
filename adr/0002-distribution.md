# 0002 Pin host membership and verify receipts

Accepted 2026-12-12

Hosts have different timing histories and core counts. Independent global
balancing can assign one case twice and leave another without an owner.

Deal sorted names across a fixed host count. Balance by duration only within
each host. Require one successful observation per assigned case and verify
all receipts against the revision, run and toolchain. Pin one binary digest
on Actions. Let heterogeneous Macs build independently in isolated checkouts.

The slowest host determines completion. Rebalancing across hosts needs a
single published plan or a coordinator that can revoke assignments. Today
a failed host requires a new sweep. Receipts rely on trusted workers.
