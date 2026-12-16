// layout.buildDirectory must be FIRST — before the plugins block.
// On Windows and macOS the filesystem is case-insensitive, so Gradle's default
// `build/` output directory would collide with our uppercase `BUILD` script.
// Moving the output to `gradle-build/` sidesteps that collision entirely.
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
    // Pre-built JARs from sibling packages (built by BUILD/BUILD_windows scripts).
    // Note: sql-backend uses rootProject.name = "sql-backend" (no prefix);
    // the other packages include "coding-adventures-" prefix in the JAR name.
    implementation(files("../sql-backend/gradle-build/libs/sql-backend-0.1.0.jar"))
    implementation(files("../sql-planner/gradle-build/libs/coding-adventures-sql-planner-0.1.0.jar"))
    implementation(files("../sql-optimizer/gradle-build/libs/coding-adventures-sql-optimizer-0.1.0.jar"))
    implementation(files("../sql-codegen/gradle-build/libs/coding-adventures-sql-codegen-0.1.0.jar"))
    implementation(files("../sql-vm/gradle-build/libs/coding-adventures-sql-vm-0.1.0.jar"))
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// The suite is a plain main() on test-bootstrap's L0 runner (TAP output), not a
// JUnit run, so Gradle's own `test` task is disabled and delegates to runTests.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.minisqlite.MiniSqliteTestKt")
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
                minimum = "0.80".toBigDecimal()
            }
        }
    }
}

tasks.named("check") {
    dependsOn(tasks.jacocoTestCoverageVerification)
}
