# UI96 baseline: past platform bugs, classified by tier

Evidence behind UI96 §11.3. Each line of a reading is one GitHub issue in this
repository: the issue number, the platform, the tier that could have caught it,
and one line of reasoning.

| Column | Meaning |
|---|---|
| 1 | issue number |
| 2 | platform (`android`, `apple`, `win`, `qt`, `flutter`, `web`, `native`) |
| 3 | `A` the Rust simulator, `B` generated code on a fake host, `C` only a real device or emulator, `I` intermittent, `X` excluded (not a platform bug) |
| 4 | the reason |

`reading-1.tsv` and `reading-2.tsv` are two classifications of the same 218
issues. They agree on 210 (96.3 %). They were made by one reader in one
sitting, so they are **not** independent. `reading-3-blind.tsv` is an independent
blind reading by a different reader (§11.3 compares them). The catch rate is
(A + B) / (A + B + C) with a 95 % Wilson interval.
