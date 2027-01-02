- The unary ALU codes are documented correctly: the lane emits 12..15 (`op = {h_unary, ir[6],
  ...}`), never 8..11. New `LaneOut::op` tap and a test asserting the exact code for all 256
  bytes. `the_alu_op_codes_are_what_the_lane_builds` now asserts it.
