- Slice **G1-05**, the shader decoder `ig1_decoder`, **generated from the ISA table**: each
  control line is a predicate over `ingotg1_isa::opcodes::Instr`, evaluated on all 256 bytes
  and minimised (Quine-McCluskey, greedy cover) into gates; the destination-register field
  positions are derived from the ISA decoder too. 39 cells (the spec estimated about 70).
  `go = NOT done_eff` gates every state-changing line.
