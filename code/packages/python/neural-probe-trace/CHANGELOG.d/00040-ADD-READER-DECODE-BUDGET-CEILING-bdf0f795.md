## Add reader decode budget ceiling

Add keyword-only `max_budget_bytes` to `decode` as an optional strict-u32
ceiling on the declared logical ring budget. Over-ceiling images are refused
before ring construction; the v1 wire format and default decode behavior are
unchanged. This is logical-budget restart admission control, not a hard bound
on total interpreter memory.
