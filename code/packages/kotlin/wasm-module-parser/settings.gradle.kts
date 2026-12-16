rootProject.name = "wasm-module-parser"
includeBuild("../wasm-leb128")
includeBuild("../wasm-types")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
