# Typed CFG Adapter

## Purpose

Lower independently decoded canonical typed IR to a validated symbolic ternary
control-flow plan, retaining typed operands, source provenance and actual
input effects.

## Ownership

This boundary is owned by `function:typed-cfg-adapter`. It prepares parallel
phi-edge transfers, relative guest state cells and address relocation against
an explicitly proposed physical layout. It does not execute that plan.

## Prohibitions

Do not choose guest branches on the host, invent SSA values, treat a proposed
code length as verified code, or publish an unlinked CFG as executable
Malbolge.

## Navigation

- [`composition/lib.rs`](composition/lib.rs): canonical typed CFG admission.
- [`composition/phi_edge_transfers.rs`](composition/phi_edge_transfers.rs):
  predecessor-specific parallel transfers.
- [`composition/state_operations.rs`](composition/state_operations.rs):
  frame-relative typed operation operands.
- [`composition/state_storage.rs`](composition/state_storage.rs):
  disjoint state cells and copy scheduling.
- [`composition/state_relocation.rs`](composition/state_relocation.rs):
  source-authenticated address relocation.

Physical guest instruction encoding, final layout and executable publication
remain independently verified backend obligations.
