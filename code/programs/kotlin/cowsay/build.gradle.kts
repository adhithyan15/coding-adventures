// cowsay — routed through paint-vm-ascii (Kotlin port). See
// code/specs/cowsay-paintvm-pipeline.md for the full design rationale.

layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    application
}

group = "com.codingadventures"
version = "0.1.0"

repositories {
    mavenCentral()
}

dependencies {
    implementation("com.codingadventures:cli-builder")
    implementation("com.codingadventures:paint-instructions")
    implementation("com.codingadventures:paint-vm-ascii")

    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
    }
}

application {
    mainClass.set("com.codingadventures.cowsay.MainKt")
}

// Tests run on test-bootstrap's L0 runner (TAP v14), not JUnit.
val runTests by tasks.registering(JavaExec::class) {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.cowsay.TestMainKt")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
