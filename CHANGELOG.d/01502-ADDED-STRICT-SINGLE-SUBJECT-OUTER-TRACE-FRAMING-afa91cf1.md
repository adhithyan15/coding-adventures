### [Added] Strict single-subject outer trace framing

- Add bounded pure trace framing for the fixed native pilot: bind first exec to trusted context, account for every single-PID syscall record and require a matching terminal lifecycle. Preserve unknown syscall semantics and candidate output as data, with no capability verdict.
- Request verbose outer trace structures and a bounded string cap; refuse abbreviations, malformed records and unsupported process/lifecycle shapes. Strict semantics, startup policy, runtime authentication and full evidence/approval binding remain required; no F13 pass.
