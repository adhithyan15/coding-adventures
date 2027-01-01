# MX04 logical buffer usage of a placed graph

## Report contract

`matrix-runtime::placed_buffer_usage` accepts a placed `ComputeGraph` and returns one logical usage row per executor that owns at least one ingress or explicitly allocated buffer. Rows are ordered by executor ID. The report reuses the schedule ledger for memory-budget admission and accepts no registry, cost model, or availability snapshot.

Each row contains four values.

| Field | Meaning |
| --- | --- |
| `ingress_bytes` | Live requested bytes after admitting every input and literal and before the first placed operation |
| `peak_bytes` | Highest live requested-byte total, including ingress |
| `peak_at` | Ingress, or the zero-based index of the earliest placed operation at which the total reached that peak |
| `final_live_bytes` | Live requested bytes immediately after the last placed operation |

Input sizes come from their shape and dtype. Literals contribute their supplied byte extents. An explicit allocation adds its declared bytes to the executor that owns its residency. A free removes the exact preceding allocation for that residency. The residency combines executor ID and buffer ID, so the same numeric buffer ID on two executors describes two separate allocations.

A transfer can run while its source and destination allocations are both live. Their explicit allocation lifetimes charge each executor accordingly. Compute and Transfer records themselves do not allocate, and their positions remain in the placed-operation index space. There is no inferred release at the end. A row with zero peak has an ingress peak by definition, even if a zero-byte allocation first names its executor later. On ties, retain the first boundary. An empty schedule with no ingress returns an empty map.

## Error and budget behavior

The report uses the existing `MemoryPlanError` ledger variants for input-size overflow, live-byte overflow, duplicate live allocation, and a free of an unknown or already released residency. It stops at the first such condition in admission and operation order and returns no partial rows. This is a scan of the buffer schedule. Full placed-graph structural and numerical validation is the independent `ComputeGraph::validate` contract.

Memory-budget planning keeps the ordinary plan, equality acceptance, candidate order, and first-exceeded-executor behavior. Its ledger now takes peak values from the same report. An empty budget still uses ordinary placement without rescanning.

These are logical requested bytes in an individual schedule. The report has no reservation effect and does not measure resident host or device memory, driver allocations, transient transfer staging, or application state.

## Acceptance

Verify ingress-only and empty schedules, exact equality, distinct residency on each side of a transfer, repeated peaks, absolute operation indices, zero-byte allocation, nonzero final live bytes, checked overflow and deterministic rejection. Compare bounded generated placed schedules with an independent live-set sum. Replay selected CPU, Apple Metal and mixed schedules against an independent numeric reference and a separate sum of every admitted logical lifetime, with no performance claim.
