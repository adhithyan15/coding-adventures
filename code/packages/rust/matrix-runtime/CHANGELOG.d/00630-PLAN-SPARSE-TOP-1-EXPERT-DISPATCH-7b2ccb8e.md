## [Unreleased] — Plan sparse top-1 expert dispatch

Plan one expert per row from finite F32 router logits. Resolve ties by
expert index and return only active groups in canonical order with the
original row indices. Validate dimensions and score finiteness before
returning a plan for the caller to dispatch.
