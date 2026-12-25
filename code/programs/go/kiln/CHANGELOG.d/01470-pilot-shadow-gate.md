The pilot's shadow job (KILN22 slice 2). `kiln pilot gate` and `kiln pilot
validate` are built in CI from the base commit, run `typescript/lz77` with Kiln
beside its `BUILD` file, and compare the two: overall result, test names, line
and branch coverage, and compiled files. The test library is served from base
as well, so a change never judges itself. lz77 is marked `shadow` in
`code/kiln/owners/`, and the `kiln-pilot` job is required by "CI gate", which
accepts only `success`. The macOS leg runs daily. Nothing is skipped yet, and
the guard of section 5.5 is still to come, so the calling workflow is still
read from the change. The `sabotage` action is not wired yet.

After review: the job summary file is replaced rather than appended to, so a
`BUILD` line cannot forge or hide it; a head path spelled like a judge path, an
action input outside the package and the judge, and a test tool taken from
somewhere else are refused; a push of more than one commit fails; a `BUILD`'s
report file is opened without following links.
