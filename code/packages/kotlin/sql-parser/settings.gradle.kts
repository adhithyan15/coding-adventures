rootProject.name = "sql-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../sql-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
