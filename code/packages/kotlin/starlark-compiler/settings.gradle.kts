rootProject.name = "starlark-compiler-kotlin"

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
includeBuild("../../java/test-bootstrap")
