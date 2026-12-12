# venture-browser-visual-fixtures

Reusable deterministic visual acceptance for Venture's shared browser
pipeline and generated hosts.

Compact convergence pages cover flex, grid, positioned/clipped, CSS table,
float/exclusion, fragmented inline-box, intrinsic replaced formatting, and
generated pseudo-content/list markers
and reusable visual effects
and layered CSS backgrounds with joined per-side borders and rounded overflow
through one geometry-and-paint oracle shared by every host.

The form-control convergence page includes normal, flex, grid, table, float,
disabled, checked, select, appearance, and canonical
date/month/week/time/datetime-local/color and file accept/multiple cases. It preserves stable retained
control regions for shared interaction and host paint gates.

`load_image_map_page` keeps client-side image-map association, shape geometry,
first-match overlap order, navigation targets, and accessible names in shared
layout, paint, and browser-session policy for every host.

`load_backgrounds_page` ratchets multiple gradient layers, painting boxes,
repeat metadata, normalized elliptical clips, overflow descendants, and
solid/dashed/dotted/double border sides through the shared scene.

`load_effects_page` ratchets rounded backgrounds, subtree opacity, affine
transforms and origins, filters, shadows, blending, isolation, and transformed
link hit regions without relying on platform screenshots.

The crate owns one versioned Mosaic-era page and its resources, deterministic
text measurement/shaping services, element and link geometry capture, full
RGBA screenshots, and exact structural screenshots. Structural screenshots
mask platform-font glyph pixels while retaining layout-driven images,
fallbacks, decorations, clipping, backgrounds, and viewport translation. This
keeps the exact ratchet portable across CoreText, DirectWrite, and Cairo hosts.

Generate inspectable PNG artifacts with:

```sh
cargo run -p venture-browser-visual-fixtures --example capture -- target/venture-visuals
# or one named fixture: default, subresource-lifecycle, grid, flex, table, float, positioned
cargo run -p venture-browser-visual-fixtures --example capture -- target/venture-visuals grid
```

Host launch tests should serve `fixture_response` from their existing local
HTTP server and report the shared frame and scroll probes. They should not copy
the fixture HTML or invent toolkit-specific visual baselines.

`capture_subresource_lifecycle` records the document-first placeholder frame,
ordered requests, reverse-order completion diagnostics, completion-discovered
imports, and converged visual capture. The page combines imported/inline CSS,
custom properties, viewport media, structural/attribute selectors, and edge
shorthands, making it the shared acceptance seam for scheduler, cascade, and
repaint behavior.

`load_international_page` provides a second non-golden fixture for reusable
text-flow acceptance. It covers inherited RTL content, isolate and embedding
controls, CJK wrapping without spaces, dictionary-segmented Thai/Lao/Khmer,
combining and emoji graphemes, and script/symbol font-fallback runs.

`isolated_gpu_layer_scene` and `assert_isolated_gpu_layer_pixels` form a
backend-neutral GPU composition oracle. The fixture catches flattened child
opacity, reordered filters, and incorrect destination-aware blending without
depending on a host toolkit or platform screenshot baseline. Both Metal and
WGPU consume this oracle; WGPU runs it whenever an offscreen adapter is
available, covering Metal, Vulkan, DX12, and software implementations through
one executor contract.
