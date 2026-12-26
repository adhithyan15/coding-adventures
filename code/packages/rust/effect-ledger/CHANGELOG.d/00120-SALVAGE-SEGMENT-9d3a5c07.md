## One reserved segment is left for a salvage

- The worst-case snapshot must fit in `reserve_segments - 1`, so a full ledger
  still compacts after a salvage that spends a segment on its mark. A log holds
  slightly fewer entries for the same reserve.
- Tests for the two run-number guards: 0, and a live attempt's number.
