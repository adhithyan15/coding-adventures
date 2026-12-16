rootProject.name = "cli-builder"

includeBuild("../test-bootstrap")
// The spec is read with the in-repo JSON stack (json-value and its parser
// chain) instead of Jackson; all of it is consumed as composite builds.
includeBuild("../grammar-tools")
includeBuild("../graph")
includeBuild("../directed-graph")
includeBuild("../lexer")
includeBuild("../parser")
includeBuild("../json-lexer")
includeBuild("../json-parser")
includeBuild("../json-value")
