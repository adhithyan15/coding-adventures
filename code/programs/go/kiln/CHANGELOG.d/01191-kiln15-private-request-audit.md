Added a private default-off native request audit consumer. Existing command
wrappers remain on their prior receipt paths. Selected audit compares caller
intent after successful cleanup and before output publication; it is not proof
of execution or authorization for cache, SDK, site, or Warrant behavior. The
focused in-process KILN15 acceptance controls require a static `CGO_ENABLED=0`
test binary; dynamic hosts are unsupported for those controls.
