import org.jetbrains.kotlin.gradle.dsl.JvmTarget

layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
}

group = "com.codingadventures"
version = "0.2.0"

repositories {
    mavenCentral()
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
    }
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

// The canonical replay test stays outside the publishable package, while
// Gradle compiles it against the package API as test-only source.
kotlin.sourceSets.getByName("test").kotlin.srcDir(
    file("../../../specs/fixtures/historical-unix-v1/test-adapters/kotlin"),
)

dependencies {
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
    testImplementation("com.codingadventures:json-value")
}

// Tests are a test-bootstrap L0 suite with a main(), not a JUnit discovery run.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("codingadventures.unixhistory.ModelTestKt")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
