rootProject.name = "test-bootstrap-kt"

// The Kotlin package is a binding over the Java PBT engine (VER05f): it reuses
// the engine as a composite build rather than carrying a second one. Gradle
// substitutes the `com.codingadventures:test-bootstrap` dependency with it, and
// The build-tool dependency marker lives in BUILD; this Gradle edge keeps the
// composite build using the same Java engine during execution.
includeBuild("../../java/test-bootstrap")
