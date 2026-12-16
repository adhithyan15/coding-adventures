import org.gradle.testing.jacoco.plugins.JacocoTaskExtension
import org.gradle.testing.jacoco.tasks.JacocoCoverageVerification
import org.gradle.testing.jacoco.tasks.JacocoReport

layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.1.0"

repositories {
    mavenCentral()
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
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.wasmruntime.WasmRuntimeAllTests")
    outputs.upToDateWhen { false }
}

// Coverage is measured on the runTests JavaExec (the suite's real runner),
// not on the disabled Gradle `test` task.
jacoco.applyTo(runTests.get())
runTests.configure {
    extensions.configure<JacocoTaskExtension> {
        destinationFile = layout.buildDirectory.file("jacoco/runTests.exec").get().asFile
    }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

val jacocoRunTestsReport = tasks.register<JacocoReport>("jacocoRunTestsReport") {
    group = "verification"
    dependsOn(runTests)
    executionData(runTests)
    sourceSets(sourceSets["main"])
    classDirectories.setFrom(sourceSets["main"].output)
    reports {
        xml.required.set(true)
        html.required.set(true)
    }
}

tasks.named("check") {
    dependsOn(jacocoRunTestsReport)
}
