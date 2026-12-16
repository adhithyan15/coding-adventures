rootProject.name = "cli-builder"

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
// The spec is read with the in-repo JSON stack (java/json-value and its parser
// chain) instead of Jackson, consumed as composite builds. The Kotlin
// test-bootstrap above already pulls in the Java test-bootstrap engine.
includeBuild("../../java/test-bootstrap")
includeBuild("../../java/grammar-tools")
includeBuild("../../java/graph")
includeBuild("../../java/directed-graph")
includeBuild("../../java/lexer")
includeBuild("../../java/parser")
includeBuild("../../java/json-lexer")
includeBuild("../../java/json-parser")
includeBuild("../../java/json-value")
