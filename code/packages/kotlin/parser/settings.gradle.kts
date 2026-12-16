rootProject.name = "parser"

includeBuild("../grammar-tools")
includeBuild("../graph")
includeBuild("../directed-graph")
includeBuild("../lexer")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
