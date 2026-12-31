## [Unreleased] — Plan against live executor buffer budgets

Add opt-in placement admission against caller-supplied available bytes.
Compare the existing cost-ranked plan's explicit live allocations with
the snapshot and retry other executors, including CPU, if needed. Count
initial inputs and literals, transfer overlap, and outputs until their
planned frees. Leave allocator reservations and backend scratch to the
execution layer.
