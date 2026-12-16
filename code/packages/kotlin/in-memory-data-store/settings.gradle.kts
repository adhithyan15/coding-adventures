rootProject.name = "in-memory-data-store"
includeBuild("../in-memory-data-store-engine")
includeBuild("../in-memory-data-store-protocol")
includeBuild("../radix-tree")
includeBuild("../resp-protocol")
includeBuild("../hyperloglog")
includeBuild("../skip-list")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
