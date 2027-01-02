# MX04 companion for sparse top-1 dispatch

[MX04](MX04-compute-runtime.md) places graph operations on executors.
An expert dispatch caller can first convert router logits into a
row assignment and an active expert roster using `matrix_runtime::plan_top1`.
This step computes a schedule from values alone. Only its caller decides
whether to read expert parameters or submit work.

## Input and ordering

The input is a flat F32 slice in row-major order with an explicit row count
and expert count. Dimensions and indices use `usize`. The expert count must
be positive. A batch with zero rows and zero scores produces an empty plan.
A nonempty row contains one finite score per expert.

The planner checks the expert dimension, checks the dimension product for
overflow, and checks the score count before reading scores. A nonfinite
score yields an error identifying its first row and expert in row-major
order. Each row selects the smallest expert index with a maximum score.
Positive zero and negative zero are numerically equal for routing.

## Dispatch roster

The plan exposes the selected expert for each input row and a list of
groups ordered by ascending expert index. Each group contains the original
row indices in ascending order. Every row appears exactly once. An expert
with no selected rows has no group.

The planner scans the supplied dense logits and groups the winning rows.
Owned storage depends on the number of rows and active experts. The
planner does not allocate a slot per expert. It reads no files, queries no
executor, and uses no graph, device, or wire changes.
