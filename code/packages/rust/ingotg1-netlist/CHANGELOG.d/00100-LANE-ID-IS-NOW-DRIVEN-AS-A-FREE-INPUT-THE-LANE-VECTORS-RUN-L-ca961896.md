- `lane_id` is now driven as a free input: the lane vectors run `lane_step` directly with `x`
  and `lane_id` independent (the earlier `array_step` vectors tied `lane = k`, `x = 4g + k`, and
  a lane wired to `x[1:0]` passed). New sabotage controls `LaneIdFromX` and `LaneIdHighZero`,
  rejected on the four `RDS LANE` bytes and the registers only.
