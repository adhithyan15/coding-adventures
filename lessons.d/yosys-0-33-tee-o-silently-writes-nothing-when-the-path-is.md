---
category: Testing & coverage
---

# Yosys 0.33 tee -o silently writes nothing when the path is in quotes, so a stat parsed from that file reads empty

**What happened.** While writing `votes.sh` for `ingotg1-verilog-votes` the Yosys script
`tee -q -o "$W/g1.generic.stat" stat` exited 0 and wrote no file, so every later `sed` and
`awk` read nothing and the vote reported "no cell count". Yosys splits the command line on
spaces and does not strip quotes for `tee -o`, so it opened a file whose name contained the
quote characters (or none). The same script's `read_verilog "path"` accepts quotes, which hid
the difference.

**Fix.** Pass the path to `tee -o` unquoted. The script already restricts every path pasted
into a Yosys command to `[A-Za-z0-9_./+-]` (`safe_path`), so no quoting is needed.

**Do differently.** When a script parses a tool's output file, assert that the file exists
and is non-empty before parsing, and fail with the file name; an empty parse is otherwise
indistinguishable from "the design has no cells".
