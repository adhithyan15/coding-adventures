## [Unreleased] — Local buffer release settlement

Add an in-process pool for exclusively owned CPU or native allocations. Generation-bound tickets let callers recover lost release replies, distinguish definitive refusals from unresolved completion, and preserve the shared payload charge until release settles. Existing MX03 transport stays compatible.
