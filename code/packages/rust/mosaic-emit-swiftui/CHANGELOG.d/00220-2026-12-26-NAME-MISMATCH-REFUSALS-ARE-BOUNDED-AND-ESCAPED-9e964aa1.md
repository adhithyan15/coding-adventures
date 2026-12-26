## 2026-12-26 (Name-mismatch refusals are bounded and escaped)

A `ComponentNameMismatch` refusal now echoes each name escaped and cut after 80
characters (`moslayout_compiler::echo_component_name`). Before, a 100,000-character
name made a 100,000-character diagnostic and control characters passed through
(#23592).

