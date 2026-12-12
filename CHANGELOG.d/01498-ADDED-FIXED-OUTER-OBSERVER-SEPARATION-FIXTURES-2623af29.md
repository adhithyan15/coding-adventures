### [Added] Fixed outer observer separation fixtures

- Add a fixed trusted-tool Docker observer selftest with separate subject/trace export, uid/capability/environment controls, harmless trace-file/signal denials, bounded host calls and exact scoped cleanup.
- Preserve its diagnostic-only scope: it accepts no candidate program, supplies no generic trace verification or publication authority, and leaves F13 unavailable.
