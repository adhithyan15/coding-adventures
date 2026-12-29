## Unreleased — a budget stop is at a lap end

- No code change in this crate. `board-vm-runtime` now checks the instruction
  budget only at slice entry and after taken backward jumps (BVM03,
  "Instruction Budget"), so the ejected blink program run with
  `EJECTED_INSTRUCTION_BUDGET` (100) stops at the first lap end at or past
  100: 3 setup instructions and nine 11-instruction laps, 102.
- The two ejected-boot diagnostic tests expect `instructions_executed` of 102.
- The firmware's background polling passes
  `DEFAULT_BACKGROUND_INSTRUCTION_SLICE`, which `board-vm-device` now defines
  as 1: one lap of the program's loop per poll.
