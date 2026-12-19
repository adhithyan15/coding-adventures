rootProject.name = "build-tool"

// Tests run on the in-repo harness and decode fixtures with the in-repo JSON
// stack, all consumed as composite builds (no JUnit, no Jackson). The chain
// mirrors json-value's own settings plus json-value itself.
includeBuild("../../../packages/java/test-bootstrap")
includeBuild("../../../packages/java/grammar-tools")
includeBuild("../../../packages/java/graph")
includeBuild("../../../packages/java/directed-graph")
includeBuild("../../../packages/java/lexer")
includeBuild("../../../packages/java/parser")
includeBuild("../../../packages/java/json-lexer")
includeBuild("../../../packages/java/json-parser")
includeBuild("../../../packages/java/json-value")
