// build.gradle.kts — Gradle build script for the Kotlin sql-codegen package.
//
// The layout.buildDirectory override is REQUIRED to avoid a collision between
// Gradle's default "build/" output directory and the "BUILD" script file on
// case-insensitive filesystems (macOS, Windows).  "gradle-build/" is the
// repo-wide convention for Java/Kotlin packages.  (Lesson #48 in lessons.md.)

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

// Pin the JVM target so the compiled class files are compatible with the JDK
// version the CI runner provides via actions/setup-java.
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
    // We consume pre-built JARs from sibling packages rather than wiring up a
    // project() dependency.  The BUILD script pre-compiles both JARs before
    // running tests, ensuring they exist at this path.
    implementation(files("../sql-planner/gradle-build/libs/coding-adventures-sql-planner-0.1.0.jar"))
    implementation(files("../sql-optimizer/gradle-build/libs/coding-adventures-sql-optimizer-0.1.0.jar"))

    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// The suite is a plain main() on test-bootstrap's L0 runner (TAP output), not a
// JUnit run, so Gradle's own `test` task is disabled and delegates to runTests.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.sqlcodegen.SqlCodegenTestKt")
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
