rootProject.name = "wasm-runtime"
includeBuild("../wasm-execution")
includeBuild("../wasm-module-parser")
includeBuild("../wasm-types")
includeBuild("../wasm-validator")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
