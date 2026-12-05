### Add the products site (catalog and product pages) on Forme

- New `code/sites/products` Forme site (PF00 PF-010): a catalog at
  `/coding-adventures/products/` grouped by the seven product lines, and one
  page per `data/<slug>.product` record, with seed pages for `build-tool`,
  `kiln` and `lattice`.
- Ships no JavaScript, builds reproducibly (two clean builds are byte-identical),
  and fails closed on a claims lint (closed status and badge vocabulary, paths
  exist, `Live` backed by a deployed route, privacy deny-list).
- New `.github/workflows/deploy-products.yml` deploys into `products/` on
  gh-pages without touching sibling directories.
