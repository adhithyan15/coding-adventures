### Changed - shared package-reference resolver

Pipeline mode now uses `mosaic-package-resolver::LayoutPackageResolver` for
`pkg::P::C` layout inlining instead of carrying a private resolver copy inside
the CLI crate.

