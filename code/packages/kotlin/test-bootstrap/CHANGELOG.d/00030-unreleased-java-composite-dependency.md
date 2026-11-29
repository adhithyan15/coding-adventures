# Declare the Java composite-build dependency

The Kotlin test-bootstrap BUILD front now explicitly declares its
`java/test-bootstrap` dependency, keeping isolated build planning aligned with
the Gradle composite build used by the package.
