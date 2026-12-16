rootProject.name = "paint-vm-ascii"

// Include the paint-instructions package as a composite build. See
// barcode-2d/settings.gradle.kts for the full explanation of how this works.
includeBuild("../paint-instructions")

includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
