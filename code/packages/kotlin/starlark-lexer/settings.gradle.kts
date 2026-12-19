rootProject.name = "starlark-lexer"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
