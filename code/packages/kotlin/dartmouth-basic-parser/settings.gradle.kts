rootProject.name = "dartmouth-basic-parser"

includeBuild("../grammar-tools")
includeBuild("../lexer")
includeBuild("../parser")
includeBuild("../dartmouth-basic-lexer")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
includeBuild("../../java/test-bootstrap")
