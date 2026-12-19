rootProject.name = "verilog-parser"

includeBuild("../grammar-tools")
includeBuild("../lexer")
includeBuild("../parser")
includeBuild("../verilog-lexer")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
