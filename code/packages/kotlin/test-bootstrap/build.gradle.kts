// Build configuration for the Kotlin PBT binding (VER05f, VER06g).
//
// No engine lives here: the Java package `test-bootstrap` (VER05e) is pulled in
// as a Gradle composite build (see settings.gradle.kts). `check` fails below 95%
// line coverage of the Kotlin sources.
//
// Self-hosting (B06a wave (c)): this package's own unit tests run on its own L0
// runner via `runTests` (SelfTest.kt), not on JUnit / kotlin.test.  The test
// source set sees the main classes directly, so there is no dependency on the
// published `test-bootstrap-kt` coordinate.  SelfTest carries a built-in
// count + canary guard because a runner cannot vouch for itself.

import org.gradle.testing.jacoco.plugins.JacocoTaskExtension

layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.2.0"

repositories { mavenCentral() }

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
    compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21) }
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    api("com.codingadventures:test-bootstrap")
}

// Runs SelfTest.main (TAP v14 on stdout, exit 0 only if every case passed AND
// the SelfTest count/canary guard held).  The test runtime classpath already
// contains the main classes and the included Java engine.
val runTests by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.testbootstrapkt.SelfTestKt")
}

// The `test` task no longer executes anything itself; it just triggers runTests
// so `gradle test` / `gradle check` keep their usual meaning.
tasks.test {
    enabled = false
    dependsOn(runTests)
}

jacoco { toolVersion = "0.8.14" }

// Attach the JaCoCo agent to the JavaExec run (the `test` task runs nothing, so
// the default jacoco hook on it would record nothing).
jacoco.applyTo(runTests.get())
runTests.configure {
    extensions.configure<JacocoTaskExtension> {
        destinationFile = layout.buildDirectory.file("jacoco/runTests.exec").get().asFile
    }
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData(runTests)
    reports { xml.required.set(true); html.required.set(true) }
}

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData(runTests)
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

val syncRuntimeJars by tasks.registering(Sync::class) {
    from(configurations.runtimeClasspath)
    from(tasks.jar)
    into(layout.buildDirectory.dir("runtime-libs"))
}

tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification, syncRuntimeJars) }
