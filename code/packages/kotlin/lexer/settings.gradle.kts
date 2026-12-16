rootProject.name = "lexer"

includeBuild("../grammar-tools")
includeBuild("../graph")
includeBuild("../directed-graph")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
