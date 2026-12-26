#!/usr/bin/env bash
# Yosys generic synthesis, structural checks and an area budget.
#
#   * `hierarchy -check` and `check -assert`: no missing modules, no
#     multiple drivers, no undriven wires used, no combinational loops.
#   * Every flip-flop has an asynchronous reset (only the reset-carrying
#     generic flop types may appear).  This is the "all register flops are
#     reset" design rule, checked on the synthesised design.
#   * The flop count is pinned: it changes only when the design does.
#   * Generic cell count within CELL_BUDGET.  This is a regression budget
#     on Yosys generic cells, NOT the real sky130 area; the hardening run
#     (gds workflow) reports that.
# Run from the repository root.
set -euo pipefail
CELL_BUDGET=1700
FLOPS_EXPECTED=231
ALLOWED_FLOPS='^\$_(DFF_PN0_|DFFE_PN0P_|DFFE_PN0N_)$'
stat=$(mktemp)
trap 'rm -f "$stat"' EXIT
yosys -V
yosys -q -p "read_verilog src/ingot_g1_core.v src/tt_um_adhithyan15_ingot_g1.v; \
  hierarchy -check -top tt_um_adhithyan15_ingot_g1; proc; flatten; opt; techmap; opt; \
  check -assert; tee -q -o $stat stat -json"
# The JSON form of `stat`, read with jq: steadier across Yosys versions than
# the text table.
jq '.design | {num_cells, num_cells_by_type}' "$stat"
cells=$(jq -e '.design.num_cells' "$stat") || { echo "synth: no cell count in the stat output"; exit 1; }
flops=0
bad=0
while read -r type count; do
  case "$type" in
    *DFF*|*LATCH*|*SR_*)
      if [[ "$type" =~ $ALLOWED_FLOPS ]]; then
        flops=$((flops + count))
      else
        echo "synth: storage cell without the expected async reset: $type x $count"
        bad=1
      fi ;;
  esac
done < <(jq -r '.design.num_cells_by_type | to_entries[] | "\(.key) \(.value)"' "$stat")
if [ "$bad" != 0 ]; then exit 1; fi
if [ "$flops" != "$FLOPS_EXPECTED" ]; then
  echo "synth: $flops flops, expected $FLOPS_EXPECTED"
  exit 1
fi
if [ "$cells" -gt "$CELL_BUDGET" ]; then
  echo "synth: $cells generic cells, over the budget of $CELL_BUDGET"
  exit 1
fi
echo "synth: ok ($cells generic cells <= $CELL_BUDGET, $flops flops, all with async reset)"
