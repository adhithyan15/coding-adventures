---
category: Testing & coverage
---

# A mutation sweep's kill rate must count faults only, and its survivors reveal dead cells

The G1-08 sweep stuck every gate at 0 and 1. Sticking a BUF of a constant at that same constant changes nothing, so 38 of 5,446 edits were no-ops that no test can kill. Counting them gave 98.42% against 99.11% for the 5,408 real faults. Count a sweep's kill rate over faults only, and list the no-ops separately.

Survivors that no stimulus can kill are usually dead logic. Eight cells of the G1 chip (six decoder AND4 terms, two unused top carries) drive no output. A structural liveness pass finds them, and a probe explains the rest: the G1 timing probe is one tick from each of the 420,000 beam positions at three fixed variants (exhaustive over the positions only) and the decode probe is sampled, so say exactly that, and give each equivalent survivor a hand argument too. Classify every survivor as constant no-op, dead logic or equivalent on the probes. Never wave one away. State the fault model with the rate: single-cell output faults only.

Tarpaulin's default per-test timeout also kills a full sweep under instrumentation: pass `--timeout 1500` and keep the slow sweep `#[ignore]`d.
