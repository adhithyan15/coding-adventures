rootProject.name = "wasm-types"

includeBuild("../wasm-leb128")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
