# B+ page references

`Inspect` reports whether one page inside a B+ data reservation is the catalog
or is reached by the catalog-rooted tree. It opens one page reader, validates
the candidate address, reads the catalog, and then runs the complete shared
image walk. The walk never stops merely because it has already reached the
candidate. A valid vacant catalog protects its own page and no other page.

The result is a read-only statement about the caller's stable device view. It
does not establish allocator ownership or permit reuse; callers must combine it
with the separate durable allocator, WAL, checkpoint, and reader-lifetime
contracts. Run the three commands in `BUILD` or `BUILD_windows` from this
directory.

`InspectFrom` admits the candidate and catalog through the data layout before callback effects, requires the catalog image to match the configured page width, and admits each reachable address before forwarding its read.
