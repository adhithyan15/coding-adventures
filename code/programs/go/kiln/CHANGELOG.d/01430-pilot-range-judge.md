`kiln pilot run` now feeds the range judge (KILN22 section 4.5, #22620). The
core adds an action's `LastEnv` to its last step only, captures `BuiltFiles`
before that step and fails the action if it changes one (`built-file-changed`),
and reads the raw coverage directory within 256 files and 64 MiB, following no
link. The npm pack gates each source on the share of its code that V8 shows as
run, so a large untaken block on one line no longer passes. The line, branch and
function floors are unchanged. `typescript/lz77` passes at 99.80%.

Review fixes: raw coverage is read token by token and strictly, with limits on
scripts, functions and ranges applied before memory is held; the scratch
directory is opened from its parent, so a link put in its place is refused.
What V8 reports as executed without its having run is listed in KILN22 section
4.5; its size is not bounded by the threshold.
