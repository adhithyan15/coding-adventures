layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
    jacoco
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
    api("com.codingadventures:wasm-execution")
    api("com.codingadventures:wasm-module-parser")
    api("com.codingadventures:wasm-types")
    api("com.codingadventures:wasm-validator")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// Tests run on test-bootstrap's L0 runner (TAP v14), not JUnit.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.wasmruntime.TestMainKt")
    outputs.upToDateWhen { false }
}

// Coverage is collected from the runTests JVM (no minimum gate, as before).
jacoco.applyTo(runTests.get())

tasks.test {
    enabled = false
    dependsOn(runTests)
    finalizedBy(tasks.jacocoTestReport)
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(
        runTests.get().extensions.getByType(org.gradle.testing.jacoco.plugins.JacocoTaskExtension::class.java).destinationFile,
    )
    reports {
        xml.required.set(true)
        html.required.set(true)
    }
}
