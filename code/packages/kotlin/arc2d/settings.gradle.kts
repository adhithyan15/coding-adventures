rootProject.name = "arc2d"
includeBuild("../trig")
includeBuild("../point2d")
includeBuild("../bezier2d")

// Tests run on the in-repo Kotlin test-bootstrap harness and decode fixtures with the in-repo
// JSON stack (java/json-value and its parser chain), all consumed as composite
// builds: no JUnit, no Jackson. The Kotlin harness pulls in the Java test-bootstrap engine.
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
includeBuild("../../java/test-bootstrap")
includeBuild("../../java/grammar-tools")
includeBuild("../../java/graph")
includeBuild("../../java/directed-graph")
includeBuild("../../java/lexer")
includeBuild("../../java/parser")
includeBuild("../../java/json-lexer")
includeBuild("../../java/json-parser")
includeBuild("../../java/json-value")
