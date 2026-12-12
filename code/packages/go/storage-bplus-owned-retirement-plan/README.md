# Go B+ owned retirement plan

`Prepare` captures the selected Ready checkpoint and complete legacy WAL scan,
checks for five transaction slots, and plans a reachable empty-right-leaf
removal. It maps the retired managed page to its ownership cell and performs a
complete reference inspection before reading that cell. Protected catalog or
live-tree references refuse with `ErrProtectedCell`. The current lifecycle is
then captured and retired at the selected epoch and physical commit rank. The
left sibling, parent, and ownership page images are passed in order to the
admitted WAL transaction planner.

All lower errors retain their identity and every refusal returns a zero plan.
This is a pure planning operation: it writes and flushes nothing. The caller
holds one stable serialized device view through planning and publication.

Run the commands in `BUILD` or `BUILD_windows`. The retained Go fuzz target is
`go test -run '^$' -fuzz '^FuzzPrepareOwnedRetirement$' -fuzztime=100000x -parallel 1`.
