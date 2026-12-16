rootProject.name = "json-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../json-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
