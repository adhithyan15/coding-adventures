- The build tool now admits this unit as the Go package `go/kiln-plugins/npm`,
  with `go.mod` dependency edges, so the BUILD no longer runs Kiln's pilot
  tests itself: a change here selects `go/programs/kiln`, whose BUILD runs
  them.
