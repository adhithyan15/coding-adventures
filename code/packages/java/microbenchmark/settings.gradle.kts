includeBuild("../test-bootstrap")
includeBuild("../rank-statistics")
// Reports are read with the in-repo JSON stack (json-value and its parser chain)
// instead of Jackson; all of it is consumed as composite builds.
includeBuild("../grammar-tools")
includeBuild("../graph")
includeBuild("../directed-graph")
includeBuild("../lexer")
includeBuild("../parser")
includeBuild("../json-lexer")
includeBuild("../json-parser")
includeBuild("../json-value")
rootProject.name = "microbenchmark"
