- G1-06 review round: raw-image tests for the `start` wire into `ig1_front` (live code after
  `END`; `END` in slot 15), the `y >> 2` and three `LANE` shaders (so `y[7:6]` and every
  `lane_id` bit can show), a natural full-frame run from reset (`full_frame_*`, `#[ignore]`d in
  debug and run in release by BUILD and BUILD_windows) with its smoke twin, the shader-switch
  contract test, `TopGpu::set_rom` and range checks in `TopGpu::seek`. `ig1_lead` drops three
  dead carry-out cells (1,846 cells at (4, 8)). Spec: the shader-switch contract (section 5), the
  start-up exception (4.6, with how proofs exclude it), the measured glue size, open questions
  O11 and O12.
