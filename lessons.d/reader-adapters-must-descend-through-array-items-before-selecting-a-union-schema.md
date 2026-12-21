---
category: Python
---

# Reader adapters must descend through array items before selecting a union schema

The first live rulebook demonstration indexed the extraction schema as though
the root `items` property were itself a union. It is an array whose `items`
schema contains the union. The reader failed before model initialization, so no
completion or clinical result was produced. Retain that driver failure rather
than representing it as a model extraction error.

Use a pure tested adapter that descends through both array levels and copies the
input schema before specializing its vocabulary. Test malformed schema rejection
and non-mutation without loading weights. Keep live-reader wiring separate from
long CPU rulebook checks so a reader-adapter change does not redefine their
already-recorded execution epoch.
