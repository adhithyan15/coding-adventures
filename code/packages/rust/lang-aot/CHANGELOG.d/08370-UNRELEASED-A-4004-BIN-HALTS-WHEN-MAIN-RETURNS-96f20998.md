## Unreleased — a 4004 `.bin` halts when `main` returns

`--emit=intel4004` ended `main` with `JUN 0x000`, which restarted it. It now
ends with `HLT` (`0x01`), and an empty module emits `HLT` (#23041). The pins in
`end_to_end_smoke` change with it: Twig `5` is `D5 01`, and the Nib BCD image
runs unmodified.
