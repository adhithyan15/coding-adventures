### Fixed — content streams were written without `/Filter`

`flate_encode` returns the filter **name**, not a dictionary. Both new stream
paths matched it as a `Dict` and got an empty one, so the compressed bytes went
out with nothing marking them compressed. A reader parses them as operators,
recognises none, and renders a **blank page** — without erroring, because an
unparsable content stream is not a structural fault. `qpdf --check` was happy
throughout; the rendering oracle caught it on its first run.

