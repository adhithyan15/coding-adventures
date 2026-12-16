rootProject.name = "in-memory-data-store-engine"
includeBuild("../hash-map")
includeBuild("../hash-set")
includeBuild("../heap")
includeBuild("../hyperloglog")
includeBuild("../in-memory-data-store-protocol")
includeBuild("../radix-tree")
includeBuild("../skip-list")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
