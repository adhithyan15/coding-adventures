// Redirect Gradle's output directory away from "build/" to avoid a collision
// with our repo's "BUILD" file on case-insensitive macOS/Windows filesystems.
// See lessons.md: "Gradle 'build' directory conflicts with BUILD file".
layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
}

group = "com.codingadventures"
version = "0.1.0"

dependencies {
    // Local composite builds resolved via settings.gradle.kts includeBuild() declarations.
    // Order: leaf → root (gf256 has no local deps; barcode-2d depends on paint-instructions).
    // paint-instructions is listed explicitly because barcode-2d uses `implementation` (not `api`)
    // for it, so PaintScene is not transitively available to consumers of barcode-2d.
    api("com.codingadventures:gf256")
    api("com.codingadventures:paint-instructions")
    api("com.codingadventures:barcode-2d")

    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.qrcode.QRCodeTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
