# MX04 — Budget retry with transfer copy retirement

The opt-in `Runtime::plan_with_memory_budget_and_copy_retirement` plans a
MatrixIR graph with the caller's per-executor logical byte limits. It first
runs the existing budget planner, including its placement retries. It returns
every successful legacy schedule byte for byte and propagates every failure
except `BudgetExceeded` directly.

On `BudgetExceeded`, the runtime obtains the original cost-ranked plan and
tries one change to its buffer lifetimes. The change applies to full,
nonempty cross-executor transfers of F32 graph inputs whose values are
internal to the graph. The planner owns these fresh buffer identities for
the run. The candidate inserts an explicit `Free` of the old copy immediately
after the `Transfer`. It keeps the original placements, buffer IDs,
transfers, and output bindings.

- Transfer execution must complete and establish the destination residency
  before the following free runs. The source and destination both contribute
  to the budget at the transfer boundary.
- Inputs returned as graph outputs, final output buffers, existing frees,
  and buffers with repeated allocation identities are ineligible.
- The candidate must pass placed-schedule validation, including extent and
  current-residency checks. Ingress, compute operands and results, and each
  end of a transfer must meet the rank and axis limits advertised by the
  executor that holds or operates on that tensor. This check applies to the
  retirement retry.
- The candidate must fit the same inclusive budget. The method returns the
  original budget error when the candidate fails validation or admission.

The calculation covers explicit logical bytes. It does not reserve backend
storage or estimate scratch, staging, or physical memory use. A backend error
must stop the serialized schedule before the next operation, leaving cleanup
and retry to the execution protocol. No wire format or backend capability
changes are required.
