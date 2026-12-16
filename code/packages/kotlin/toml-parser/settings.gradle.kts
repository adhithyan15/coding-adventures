rootProject.name = "toml-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../toml-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
