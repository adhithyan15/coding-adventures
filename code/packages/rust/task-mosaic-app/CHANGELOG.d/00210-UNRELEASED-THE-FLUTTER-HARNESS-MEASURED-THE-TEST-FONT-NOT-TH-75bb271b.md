## [Unreleased] — the Flutter harness measured the test font, not the app (#14857)

`flutter test` ships a default font that measures **one em per glyph**, so every
width taken in this harness was roughly double the real thing. That distortion
is not a detail — it is the whole of #14857.

That issue reported Trestle's task row at **1076px on Flutter against 466 on
Compose**, a 2.3x layout defect that blocked `max-width` on Flutter (#14851).
Loading a real font and re-measuring the same row:

| widget | test font | real font | Compose |
| --- | --- | --- | --- |
| Edit | 68 | **48.0** | 64 |
| Delete | 97 | **53.1** | 77 |
| task name | 318 | **128.2** | 185 |
| due date | 200 | **96.1** | 133 |

With a real font Flutter is **narrower than Compose on every text widget**, and
the row sums to ~389px — comfortably inside the authored 760px cap. The toggle
button measured 64 on both backends all along, which already ruled out the
Material-minimum-size theory.

The harness now loads a real font when one is present and **proves it took
effect**: `Delete` is asserted under 75px, separating the real 53.1 from the
test font's 96.6. Without that check the load would be decoration — the suite
passes either way, because nothing else here asserts a width, and that is
exactly how this went unnoticed for so long.

Where no font file exists the check self-disables rather than failing, so the
suite still runs; only width claims lose their meaning there.

