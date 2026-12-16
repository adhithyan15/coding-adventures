rootProject.name = "lattice-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../lattice-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
