# ftl-metadata-record-slot (Go)

This pure classifier inspects the 53-byte physical envelope before selecting
one of the committed FTLM mapping or FTLE erase-intent decoders. Erased and
spent envelopes expose no record. A committed but unsupported family has a
stable typed refusal; decoder errors preserve their original identity. The
selected erase-intent stale mask is owned by the returned observation.

Run sh -e BUILD with Go 1.26. The runtime imports only standard-library and
local media modules. Use `python3 tools/check_mutations.py` to run clean-controlled terminal-dispatch,
terminal-marker, and frame-byte controls. The encoder tests compare both pinned
portable FTLE frames, all 128 stale-mask widths, every 53-byte program cut, and
the full-frame 52-byte prefix that remains spent until the terminal marker lands.
The bounded `FuzzEncodeEraseIntentSlot` target caps mask input at 128 bytes and
can be run with `go test -run=^$ -fuzz=FuzzEncodeEraseIntentSlot -fuzztime=100000x -parallel=1`.
