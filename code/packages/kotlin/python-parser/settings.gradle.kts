rootProject.name = "python-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../python-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
