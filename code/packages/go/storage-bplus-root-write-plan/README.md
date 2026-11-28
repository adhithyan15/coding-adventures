# B+ root write plan

`Seed` prepares an empty leaf followed by its catalog page. `Upsert` validates the current root and prepares either one updated leaf image or the complete left leaf, right leaf, new internal root, and catalog switch for the first root split. The package performs no device operations and returns detached full-page images in transaction order.

Run `sh BUILD` from this directory.
