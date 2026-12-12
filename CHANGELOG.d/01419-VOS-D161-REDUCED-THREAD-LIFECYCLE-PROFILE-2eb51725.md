### VOS-D161 reduced thread lifecycle profile

- Recorded a T = 2 deterministic lifecycle model with complete reduced priority and tag domains, all byte IDs, and a measured feasibility run.
- Kept the existing T = 4 planning estimate visible and marked T = 2 as a reduced profile, not a shipped configuration or kernel proof.
- Narrowly deferred `thread-any` for this first profile; production state encapsulation, Rule 5 access accounting, C02 semantic mutants, and composed-entry evidence remain open.
