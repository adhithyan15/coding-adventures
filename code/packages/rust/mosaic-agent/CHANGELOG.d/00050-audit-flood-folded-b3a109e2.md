## Security: the audit flood is bounded (review L3)

- One budget or clock refusal per window or outage is recorded; repeats are counted in `AuditRecord::suppressed` and `Grant::suppressed`.
