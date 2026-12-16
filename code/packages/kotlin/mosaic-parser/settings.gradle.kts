rootProject.name = "mosaic-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../mosaic-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
