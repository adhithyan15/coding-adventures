`kiln pilot run` now feeds the range judge (KILN22 section 4.5, #22620). The
core adds an action's `LastEnv` to its last step only, captures `BuiltFiles`
before that step and fails the action if it changes one (`built-file-changed`),
and reads the raw coverage directory within 256 files and 64 MiB, following no
link. The npm pack gates each source on the share of its code that V8 shows as
run, so a large untaken block on one line no longer passes. The line, branch and
function floors are unchanged. `typescript/lz77` passes at 99.80%.
