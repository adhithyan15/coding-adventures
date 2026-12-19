rootProject.name = "nib-wasm-compiler"

includeBuild("../../java/wasm-runtime")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
