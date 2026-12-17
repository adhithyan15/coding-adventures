rootProject.name = "wasm-execution"
includeBuild("../wasm-leb128")
includeBuild("../wasm-types")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
