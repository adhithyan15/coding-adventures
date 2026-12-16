rootProject.name = "excel-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../excel-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
