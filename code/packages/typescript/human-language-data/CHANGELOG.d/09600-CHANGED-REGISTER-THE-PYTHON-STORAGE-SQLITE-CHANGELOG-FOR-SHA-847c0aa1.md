### Changed — register the Python storage-sqlite changelog for sharding

Split `code/packages/python/storage-sqlite/CHANGELOG.md` into `CHANGELOG.d/`, so
concurrent fixes add separate files instead of sharing one append point.
