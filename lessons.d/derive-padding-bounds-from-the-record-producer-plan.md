# Derive padding bounds from the record producer plan

When validating a physical gap, derive the allowed width from the writer's
plan and header constant. LevelDB's log-fragment header is seven bytes, so a
record beginning near a block end may have zero through six bytes of
pre-header padding. A reader's shorthand or an assumed boundary can miss the
exact six-byte case. Keep the producer-derived interval in the contract and
include the maximum legal gap in tests.

category: QR / format-marker / file-format specifics
