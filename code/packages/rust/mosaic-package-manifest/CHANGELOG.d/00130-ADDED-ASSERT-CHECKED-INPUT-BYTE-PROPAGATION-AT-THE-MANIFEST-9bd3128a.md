### Added — assert checked input-byte propagation at the manifest boundary

Added deterministic one-byte-limit coverage that distinguishes a completed
match, a completed non-match, and ASCII/UTF-8 inputs over the byte budget. An
otherwise valid manifest with a package name one byte over the production
limit also proves that public `parse` preserves `RegexMatchError(InputBytes)`
for the `kebab-case` rule instead of reporting an invalid package name.

