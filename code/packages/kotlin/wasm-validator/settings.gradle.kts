rootProject.name = "wasm-validator"
includeBuild("../wasm-leb128")
includeBuild("../wasm-opcodes")
includeBuild("../wasm-types")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
