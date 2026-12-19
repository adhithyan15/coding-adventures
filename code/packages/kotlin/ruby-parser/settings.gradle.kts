rootProject.name = "ruby-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../ruby-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
