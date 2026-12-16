includeBuild("../rank-statistics")
// Reports are read with the in-repo JSON stack (java/json-value and its parser chain)
// instead of Jackson, consumed as composite builds.
includeBuild("../../java/grammar-tools")
includeBuild("../../java/graph")
includeBuild("../../java/directed-graph")
includeBuild("../../java/lexer")
includeBuild("../../java/parser")
includeBuild("../../java/json-lexer")
includeBuild("../../java/json-parser")
includeBuild("../../java/json-value")
rootProject.name = "microbenchmark-kt"
