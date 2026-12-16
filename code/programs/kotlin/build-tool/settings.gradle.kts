rootProject.name = "build-tool"

// Tests run on the in-repo Kotlin harness and decode fixtures with the in-repo
// JSON stack, all consumed as composite builds (no JUnit, no Jackson). The
// Kotlin harness pulls in the Java test-bootstrap engine itself; the rest
// mirrors json-value's own settings plus json-value.
includeBuild("../../../packages/kotlin/test-bootstrap") { name = "test-bootstrap-kt" }
includeBuild("../../../packages/java/test-bootstrap")
includeBuild("../../../packages/java/grammar-tools")
includeBuild("../../../packages/java/graph")
includeBuild("../../../packages/java/directed-graph")
includeBuild("../../../packages/java/lexer")
includeBuild("../../../packages/java/parser")
includeBuild("../../../packages/java/json-lexer")
includeBuild("../../../packages/java/json-parser")
includeBuild("../../../packages/java/json-value")
