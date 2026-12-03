layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.2.1"

repositories {
    mavenCentral()
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
        // Let our explicit null guards (InvalidShapeException) run instead of
        // the compiler-generated NullPointerException for Java callers.
        // NOTE: this is MODULE-WIDE. Any new public function with a
        // reference-typed parameter MUST carry an explicit null guard (and a
        // Java-null test), because the compiler no longer inserts one.
        freeCompilerArgs.add("-Xno-param-assertions")
    }
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.logicgates.LogicGatesTestKt")
    outputs.upToDateWhen { false }
}

jacoco { toolVersion = "0.8.12" }
jacoco.applyTo(runTests.get())

tasks.test {
    enabled = false
    dependsOn(runTests)
    finalizedBy(tasks.jacocoTestReport)
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(files(layout.buildDirectory.file("jacoco/runTests.exec")))
    reports { xml.required.set(true); html.required.set(true) }
    // `gradle test` finalizes with the report, which finalizes with the gate.
    finalizedBy(tasks.jacocoTestCoverageVerification)
}

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData.setFrom(files(layout.buildDirectory.file("jacoco/runTests.exec")))
    violationRules {
        rule {
            limit {
                counter = "LINE"
                value = "COVEREDRATIO"
                minimum = "0.95".toBigDecimal()
            }
        }
    }
}

tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification) }
