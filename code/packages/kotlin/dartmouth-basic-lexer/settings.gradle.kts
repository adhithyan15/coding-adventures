rootProject.name = "dartmouth-basic-lexer"

includeBuild("../grammar-tools")
includeBuild("../lexer")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
includeBuild("../../java/test-bootstrap")
