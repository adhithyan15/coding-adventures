# Warm displaced checkpoint lead resume

`Resume` requalifies the incomplete displaced checkpoint lead from the retained
relocation device, then applies one ordinary erase cut to that same lead. It
returns the latest immutable device on every lower outcome. A shorter retry
prefix keeps prior erased pages erased. `BeforeAccept` preserves the incomplete
marker, while `AfterMedia` and `Complete` advance wear and release the exact
page-map extent once.

Cold reconstruction and progression to another displaced block are separate
operations. The lower erase remains authoritative for its active fence, page
roles, cut validation and error order.

Run the standalone isolated mutation checks with
`python3 tools/check_mutations.py` from this package directory.
