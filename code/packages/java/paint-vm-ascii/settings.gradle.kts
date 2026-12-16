rootProject.name = "paint-vm-ascii"

// Pull in the local paint-instructions package as a composite build. See
// barcode-2d/settings.gradle.kts for the full explanation of how this works.
includeBuild("../paint-instructions")
includeBuild("../test-bootstrap")
