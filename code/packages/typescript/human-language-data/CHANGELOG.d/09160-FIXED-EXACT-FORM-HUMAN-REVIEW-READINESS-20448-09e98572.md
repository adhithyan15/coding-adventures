### Fixed: exact-form human-review readiness (#20448)

The completion planner joins each missing human-evidence mock ID to its actual
structural and teaching-prerequisite status. It exposes exact mock IDs, separates
ready and blocked portions, retains earlier eligible forms, and keeps unknown
human-status coverage from counting a track complete. The mock-status producer
reports all declared forms, including extras beyond the minimum. Human artifact
debt remains visible; no review, learner evidence or readiness credit is created.

Validation: TypeScript build; planner, CLI and producer regressions; 94.07% line
coverage across the two changed modules. The real C2 CLI dispatches seven
eligible review items and retains eighteen blocked portions; each named ready
form was checked against the production status reader. All 252 missing human
artifact slots remain in the measured projection.
