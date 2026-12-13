- Optional `screenshots` on a `.product` record (PF01 section 7): reproducible
  images with required `alt` and `caption`, intrinsic `width` and `height`, and
  the `commit` and `command` that regenerate them. `src` must be a PNG, SVG or
  JPEG directly under `data/screenshots/<slug>/`; absolute and `..` paths are
  refused. Each screenshot becomes an Image node, so Forme's resolve-assets and
  load-assets stages copy it under a content hash into `products/assets`, and the
  page renders a `<figure>` with a lazy `<img>` and a caption (styled in
  `products.css`, no inline style). The claims lint, `portfolio_claims_lint.py`
  and `verify.ts` (declared assets only, hashes match, report hashes compared
  with placeholders restored) know the field.
