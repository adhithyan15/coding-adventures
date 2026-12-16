rootProject.name = "typescript-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../typescript-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
