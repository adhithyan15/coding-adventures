rootProject.name = "javascript-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../javascript-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
