# Go B+ owned retirement commit

`Retire` prepares the Ready-gated three-image plan, appends exactly its five
records with the legacy WAL append operation, and replays the three committed
images only after all five append barriers acknowledge. The existing WAL append
receipt shape is retained, including the last attempted LSN and acknowledged
record count. A failure retains the exact lower log or data receipt and error;
retired success fields remain empty unless all data-image barriers acknowledge.

A device may persist bytes before reporting a failed operation. After an
interrupted publication, recover the current log from its checkpoint before
using the tree for another decision. The caller holds a stable serialized
device/tree interval through publication and any required recovery.

Run the commands in `BUILD` or `BUILD_windows`. The retained coverage-guided
target is `go test -run '^$' -fuzz '^FuzzRetireOwnedPage$' -fuzztime=100000x -parallel 1`.
