- Slice **G1-06**, the whole chip: `build_top(lanes, w)` (module `tt_um_ingot_g1`, the Tiny
  Tapeout ports of spec section 5), `ig1_lead` (the glue on the generic `vga-timing` brick:
  slot strobes, the 16-clock lead of `g`, `X` per lane, `Y`, `F`, `grp`, `frm`, the `hold`
  synchroniser; `lead`, `lead_module`, `LeadCfg`) and `TopGpu` (the simulation harness: up to 64
  external ROM images, one per simulator lane; `release`, `tick`, `pins`, `colour`, `syncs`,
  `seek`). 1,849 cells and 229 flip-flops at (4, 8); 1,079 and 139 at (2, 8).
