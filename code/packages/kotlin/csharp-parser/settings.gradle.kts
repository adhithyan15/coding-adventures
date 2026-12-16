rootProject.name = "csharp-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../csharp-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
