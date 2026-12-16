rootProject.name = "starlark-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../starlark-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
