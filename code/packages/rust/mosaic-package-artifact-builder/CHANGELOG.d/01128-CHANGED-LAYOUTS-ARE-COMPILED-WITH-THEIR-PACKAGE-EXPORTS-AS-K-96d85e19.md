### Changed — layouts are compiled with their package exports as known tags (#23294)

The layout compiler now refuses unknown tags and prop names, so the builder
tells it which sibling components a package's layouts may mount. The
repository guard fails on an unknown tag or prop as well as an unbound name.
