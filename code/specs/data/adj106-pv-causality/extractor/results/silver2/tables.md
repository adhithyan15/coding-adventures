# Phase 2d validation (README 13.3); generated from select_2d.json

Guard rails: template item F1 >= 0.8832, real item F1 >= 0.7492, PHEE other F1 >= 0.4875. Pass bar: silver item F1 >= 0.05.

| arm | step | thresholds item / other | template item F1 | real item F1 | PHEE other F1 | silver item F1 | guard rails failed |
|---|---|---|---|---|---|---|---|
| v2 | 4000 | 0.9 / 0.5 | 0.9032 | 0.7692 | 0.5175 | 0.0000 | (reference) |
| C1 | 250 | 0.8 / 0.5 | 0.9087 | 0.6849 | 0.5128 | 0.0000 | real |
| C1 | 500 | 0.9 / 0.5 | 0.8854 | 0.7047 | 0.5113 | 0.0000 | real |
| C1 | 750 | 0.8 / 0.5 | 0.9122 | 0.6107 | 0.5130 | 0.0253 | real |
| C1 | 1000 | 0.9 / 0.5 | 0.8733 | 0.6794 | 0.5135 | 0.0000 | real, template |
| C1 | 1250 | 0.9 / 0.5 | 0.8764 | 0.6574 | 0.5143 | 0.0000 | real, template |
| C1 | 1500 | 0.9 / 0.5 | 0.8723 | 0.6542 | 0.5126 | 0.0000 | real, template |
| C2 | 250 | 0.8 / 0.5 | 0.9091 | 0.6784 | 0.5108 | 0.0702 | real |
| C2 | 500 | 0.8 / 0.5 | 0.9143 | 0.6612 | 0.5221 | 0.0312 | real |
| C2 | 750 | 0.8 / 0.5 | 0.9058 | 0.6584 | 0.5175 | 0.0308 | real |
| C2 | 1000 | 0.9 / 0.5 | 0.8811 | 0.7526 | 0.5192 | 0.0000 | template |
| C2 | 1250 | 0.9 / 0.5 | 0.8959 | 0.7264 | 0.5198 | 0.0000 | real |
| C2 | 1500 | 0.9 / 0.5 | 0.8875 | 0.7200 | 0.5222 | 0.0000 | real |
| C3 | 250 | 0.8 / 0.5 | 0.9094 | 0.6667 | 0.5099 | 0.0351 | real |
| C3 | 500 | 0.9 / 0.5 | 0.8793 | 0.7380 | 0.5190 | 0.0000 | real, template |
| C3 | 750 | 0.9 / 0.5 | 0.8772 | 0.7077 | 0.5161 | 0.0000 | real, template |
| C3 | 1000 | 0.9 / 0.5 | 0.8945 | 0.7172 | 0.5217 | 0.0000 | real |
| C3 | 1250 | 0.9 / 0.5 | 0.8963 | 0.6995 | 0.5190 | 0.0000 | real |
| C3 | 1500 | 0.9 / 0.5 | 0.8930 | 0.7059 | 0.5204 | 0.0000 | real |

Verdict: **negative** (no configuration has a checkpoint that meets every guard rail; nothing scored on test; the dev diagnostic was skipped).
