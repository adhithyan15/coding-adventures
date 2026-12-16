rootProject.name = "java-parser"

includeBuild("../grammar-tools")

includeBuild("../lexer")

includeBuild("../parser")

includeBuild("../java-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
