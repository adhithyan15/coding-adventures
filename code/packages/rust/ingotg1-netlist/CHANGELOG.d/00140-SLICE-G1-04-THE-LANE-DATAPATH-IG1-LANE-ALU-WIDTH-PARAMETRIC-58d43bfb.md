- Slice **G1-04**, the lane datapath: `ig1_lane_alu` (width-parametric, one shared adder with
  `sub = op[1]`, ten `MUX2` per result bit; 167 cells at `W = 8`, 84 at `W = 4`) and `ig1_lane`
  (`lane`, `lane_module`, `LaneCfg`, `LaneCtl`, `LaneInputs`; register file via
  `hnl_bricks_mem::regfile`, the `RDS` mux, compare to `cond`, `c` and `d`, and the G1-02
  `lane_mask`; 363 cells and 45 flip-flops at `W = 8`). `lane_id` is a free input port;
  `lane_id_const` ties it for one lane. Dependencies added: `hnl-bricks-comb`, `hnl-bricks-mem`
  (the spec's `datapath` blocks moved there).
