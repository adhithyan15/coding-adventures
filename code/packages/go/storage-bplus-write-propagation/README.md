# B+ write propagation

`Upsert` validates a captured catalog-to-leaf path and plans one ordered edit. It emits the changed leaf first, then changed parent pairs while splits propagate upward, and finally the fresh root followed by its catalog switch when the old root splits. All returned page images are detached, and refusals return a zero plan.

Run either `sh BUILD` or the equivalent command list in `BUILD_windows` from this directory.
