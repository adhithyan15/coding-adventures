# Route Go capability-analyzer tests through native Windows CI

The Windows OS-suite registry now selects `go/ca-capability-analyzer` package
changes, so its Windows-only path-ordering tests can reach the native Windows
build-and-test step. The registry regression test keeps unrelated Go packages
outside that gate. Native analyzer execution remains pending until the route
and ordering regression are present on one exact tested head.

Part of #21041 and #20869.
