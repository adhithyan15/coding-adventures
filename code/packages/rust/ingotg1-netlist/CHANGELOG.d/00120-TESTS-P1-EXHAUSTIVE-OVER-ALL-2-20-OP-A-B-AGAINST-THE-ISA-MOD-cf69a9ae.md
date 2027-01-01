- Tests: P1 exhaustive over all 2^20 `(op, a, b)` against the ISA model (count asserted, and
  every point visited exactly once via a bitset); lane step tested against `ingotg1_isa::lane_step`
  run directly on `hw_proof::Concrete` (dev-dependency, oracle only) on 154,880 vectors
  (108,800 random with a fixed seed, plus directed vectors for every byte x go x mask state and
  every byte x edge-operand pair), with `x` and `lane_id` drawn independently over all 8 bits;
  each sabotage asserted to fail on the stated fields and bytes; a 166-mutant ALU sweep (no
  survivor) and a 365-mutant lane-plus-front sweep whose 10 survivors are asserted equal to
  its 10 dead cells (backward cone, decoder cells of the unconsumed lines); locked cell and
  flip-flop counts; hostile-input tests.
