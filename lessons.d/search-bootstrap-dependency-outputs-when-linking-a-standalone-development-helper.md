---
category: Rust
---

# Search bootstrap dependency outputs when linking a standalone development helper

The R0d grammar-generation application tried to link a retained grammar-tools
rlib while searching only its output directory and Cargo's usual debug/deps.
The repository's test bootstrap had placed transitive rlibs in their own
build/package/hash/out directories, so rustc could not resolve the crate.

Discover the retained dependency rlib directories, pass explicit dependency
search paths to the owned development application, and keep its binary/output
outside production source and old evidence targets. Select the intended normal
or instrumented artifact deliberately; instrumented dependencies also require
compatible coverage runtime linkage and fresh profile paths. Reuse does not
permit changing a historical native/profile object or adding host services to
the frontend library.
