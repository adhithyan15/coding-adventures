rootProject.name = "vhdl-parser"

includeBuild("../grammar-tools")
includeBuild("../lexer")
includeBuild("../parser")
includeBuild("../vhdl-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
