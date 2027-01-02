## [Unreleased] — Check contiguous compute region admission

Add an opt-in check for a contiguous, single-executor Compute region. Report
its required input bindings and staged write destinations. Refuse ambiguous
placement addresses and writes that redefine a tensor or reuse an occupied
allocation. Endpoint execution and completion checks remain separate.
