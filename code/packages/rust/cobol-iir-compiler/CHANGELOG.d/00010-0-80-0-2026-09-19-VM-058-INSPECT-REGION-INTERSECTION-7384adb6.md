## [0.80.0] - 2026-09-19 - VM-058 INSPECT region intersection

Preserve both BEFORE and AFTER boundaries on each INSPECT item, reject duplicate kinds, and intersect original-field windows with crossed bounds clamped empty. Tests pin oracle and compiled output independently, including multi-item and combined statements.
