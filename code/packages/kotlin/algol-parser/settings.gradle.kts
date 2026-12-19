rootProject.name = "algol-parser"

includeBuild("../grammar-tools")
includeBuild("../lexer")
includeBuild("../parser")
includeBuild("../algol-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
