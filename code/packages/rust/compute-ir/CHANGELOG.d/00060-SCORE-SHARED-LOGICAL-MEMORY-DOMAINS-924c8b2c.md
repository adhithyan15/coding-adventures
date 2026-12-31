## [Unreleased] — Score shared logical memory domains

Group executor residency by caller-defined logical memory domain using the
existing placement analysis. Report simultaneous peaks and check inclusive
domain budgets while keeping both transfer buffers live until their frees.
