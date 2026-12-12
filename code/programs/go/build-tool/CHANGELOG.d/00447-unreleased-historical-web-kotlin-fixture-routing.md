# Route historical-web vectors to the Kotlin package

The build-tool registry now selects `kotlin/historical-web` when the shared
HWEB-00 vectors change. The exact vector path is also used for fallback package
hashing and Kiln `repo_inputs`; Kotlin test-bootstrap now declares its Java
composite-build dependency to preserve the transitive Gradle closure.
