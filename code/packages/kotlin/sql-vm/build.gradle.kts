// build.gradle.kts — Gradle build script for the Kotlin sql-vm package.
//
// CRITICAL: layout.buildDirectory MUST be redirected away from "build/" to
// avoid a collision with the "BUILD" script file on case-insensitive
// filesystems (macOS HFS+, Windows NTFS).  "gradle-build/" is the repo-wide
// convention for all Java/Kotlin packages.  (lessons.md §BUILD files, lesson #48.)
//
// Dependency strategy: we consume pre-built JARs from sibling packages rather
// than using Gradle's project() dependencies.  The BUILD script pre-compiles all
// sibling JARs before running this package's tests, so the files exist at their
// declared paths when Gradle resolves them.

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

// Pin the JVM target to match the CI runner's actions/setup-java configuration.
// We deliberately do NOT use java { toolchain { languageVersion } } — that would
// ask Gradle to download a JDK, which fails on restricted CI runners.  Letting
// Gradle use the running JDK (provided by setup-java) is the correct approach.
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
    // Four sibling JARs, pre-built by the BUILD script in leaf-to-root order.
    // These paths are relative to this package's directory.
    // Note: sql-backend's rootProject.name is "sql-backend" (no "coding-adventures-" prefix);
    // the other three packages include the prefix.
    implementation(files("../sql-backend/gradle-build/libs/sql-backend-0.1.0.jar"))
    implementation(files("../sql-planner/gradle-build/libs/coding-adventures-sql-planner-0.1.0.jar"))
    implementation(files("../sql-optimizer/gradle-build/libs/coding-adventures-sql-optimizer-0.1.0.jar"))
    implementation(files("../sql-codegen/gradle-build/libs/coding-adventures-sql-codegen-0.1.0.jar"))

    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// The suite is a plain main() on test-bootstrap's L0 runner (TAP output), not a
// JUnit run, so Gradle's own `test` task is disabled and delegates to runTests.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.sqlvm.SqlVmTestKt")
    outputs.upToDateWhen { false }
}

// JaCoCo coverage configuration.  Coverage is measured on the runTests JavaExec
// (the suite's real runner), so the agent is attached there rather than to the
// disabled `test` task.  The 80% floor is unchanged from the JUnit-era build.
jacoco {
    toolVersion = "0.8.12"
}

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

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData.setFrom(
        runTests.get().extensions.getByType(org.gradle.testing.jacoco.plugins.JacocoTaskExtension::class.java).destinationFile,
    )
    violationRules {
        rule {
            limit {
                counter = "LINE"
                value = "COVEREDRATIO"
                minimum = "0.80".toBigDecimal()
            }
        }
    }
}

tasks.named("check") {
    dependsOn(tasks.jacocoTestCoverageVerification)
}
