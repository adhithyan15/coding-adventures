The pilot's shadow job (KILN22 slice 2). `kiln pilot gate` and `kiln pilot
validate` are built in CI from the base commit, run `typescript/lz77` with Kiln
beside its `BUILD` file, and compare the two: overall result, test names, line
and branch coverage, and compiled files. The test library is served from base
as well, so a change never judges itself. lz77 is marked `shadow` in
`code/kiln/owners/`, and the `kiln-pilot` job is required by "CI gate", which
accepts only `success`. The macOS leg runs daily. Nothing is skipped yet, and
the guard of section 5.5 is still to come, so the calling workflow is still
read from the change. The `sabotage` action is not wired yet.
