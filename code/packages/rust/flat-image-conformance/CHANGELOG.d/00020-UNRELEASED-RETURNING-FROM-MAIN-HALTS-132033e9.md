## Unreleased — returning from `main` halts

The 4004 tests run the unmodified image until the simulator halts. A new one
counts RAM writes: `main` writes once, then the CPU stops (#23041).
