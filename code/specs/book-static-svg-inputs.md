# Static Books SVG inputs (#12754)

Before converting an SVG, the canonical Books driver must validate its bytes
against a bounded static drawing subset. Native process isolation remains an
independent Linux boundary; neither a filename extension nor a text search for
one historical exploit is an SVG grammar.

## Accepted subset

The current inventory is 1,181 files, at most 74,502 bytes, 373 nodes, four
levels deep and a 1,030 by 1,730.49 maximum root extent. Accept UTF-8 XML in the
default SVG namespace, with static `svg`, `g`, `title`, `desc`, `rect`, `line`,
`circle`, `path`, `text` and `tspan` elements and their measured drawing,
accessibility and font attributes. The root needs positive width and height.
Bound each file at 256 KiB, 2,048 elements, depth eight and root dimensions
at 4,096 units; keep drawing numbers finite and within one million units.
These explicit safety budgets are above the measured corpus, not adjustable
by the input document.

Reject DTDs/entities before XML parsing, processing instructions, foreign or
prefixed namespaces, unknown elements/attributes, stylesheets, event handlers,
scripts, animation, images, links, external resources and all URL-valued paint.
Accept only local numeric drawing/path/transform syntax, plain font-family
names, supported enum attributes and literal colors. XML escaping in ordinary
title/description/text content must remain lossless; citation URLs are plain
text, not resource references. Do not rewrite or sanitize the input.

Validation must happen at the actual converter boundary, including fallback
renderers and non-Linux runs. Missing validation/tooling and unsupported input
fail closed before converter execution and cannot enter a successful manifest.
Diagnostics name the figure and reason. Existing strict/lenient converter
availability behavior and the Linux sandbox guarantee otherwise remain.

## Acceptance

Every current SVG passes byte-for-byte unchanged. Test actual driver dispatch
with forbidden local/network inclusion, XInclude, DTD/entity expansion, CSS,
script/event/foreign namespace and numeric/size/depth hazards, plus ordinary
static drawings, nested viewports, paths, text and escaped citations. Keep
non-vacuous positive native conversion controls and the existing Bash suites.
Require corpus generation checks and all-book compatibility before claiming
delivery. Action identity pinning remains the separate half of #12754.
