### Validated: bounded static Books SVG inputs (#12754)

Every canonical converter dispatch now recognizes the measured static drawing
grammar before invoking rsvg, Inkscape or ImageMagick. The validator rejects
external resources, foreign XML/namespaces, DTD/entities, CSS, scripts, event
handlers and unsupported attributes, with finite byte/node/depth/number/canvas
budgets. It preserves accepted bytes and ordinary escaped citation text.
Host-side reads recheck linked ancestors after any earlier native invocation.
Converter failures retain a bounded diagnostic excerpt.

Validation: all 1,181 current SVGs accepted unchanged; eight grammar/corpus/
actual-dispatch tests with 94% statement/branch coverage combined; nine real
native controls including static-SVG-to-PDF compilation and production refusal
of local/network/XInclude resources; all 14 driver guards and Bash compatibility.
Full-corpus native compatibility remains in progress with the system bidi
package absent. Action SHA pinning is the other half of #12754.
