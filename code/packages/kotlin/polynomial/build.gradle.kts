// Gradle's default output directory is "build/", which conflicts with our BUILD file
// on case-insensitive filesystems (macOS, Windows). Redirect to "gradle-build/" instead.
layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
}

group = "com.codingadventures"
version = "0.1.0"

repositories {
    mavenCentral()
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
    }
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    // Local composite build — resolved via includeBuild("../gf256") in settings.gradle.kts.
    // This gives us GF256 field operations for coefficient arithmetic.
    api("com.codingadventures:gf256")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.polynomial.PolynomialTestKt")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
