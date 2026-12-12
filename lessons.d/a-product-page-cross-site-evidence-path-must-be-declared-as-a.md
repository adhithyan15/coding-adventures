---
category: BUILD files & dependency management
---

# A product page cross-site evidence path must be declared as a products repository input

A Forme article was correctly registered as a blog source, including its
persistent identity and generated language projections. Its product page also
named the article as evidence. The Go build-tool drift guard rejected that
reference because `productsDocsPaths` did not declare it as a products input.

Source ownership and consumption are separate relationships. Registering a file
with its publishing site does not schedule every other page that consumes it.
Declare the exact cross-site path for each consumer, then run the owning build
tool's products-input drift/selection tests as well as the site builds. Do not
weaken the guard or remove useful evidence links to make CI pass.

When merging main at the same time, preserve its registry changes and regenerate
all affected projections and boundary fingerprints with the owning generators.
Changing digest pins over stale source lists does not fix a missing dependency.
