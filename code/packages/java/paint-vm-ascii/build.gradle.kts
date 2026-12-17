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

repositories {
    mavenCentral()
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
    // Local paint-instructions package for PaintScene, PaintInstruction, PathCommand.
    // Pulled in via composite build declared in settings.gradle.kts.
    api("com.codingadventures:paint-instructions")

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
    mainClass.set("com.codingadventures.paintvmascii.PaintVmAsciiTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
