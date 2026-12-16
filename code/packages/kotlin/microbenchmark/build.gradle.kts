import org.gradle.testing.jacoco.plugins.JacocoTaskExtension

layout.buildDirectory = file("gradle-build")
plugins { kotlin("jvm") version "2.1.20"; `java-library`; application; jacoco; `maven-publish` }
group = "com.codingadventures"
version = "0.1.0"
repositories { mavenCentral() }
kotlin { jvmToolchain(21) }
dependencies {
    api("com.codingadventures:rank-statistics-kt:0.1.0")
    implementation("com.fasterxml.jackson.core:jackson-databind:2.18.3")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
    testImplementation("com.codingadventures:json-value")
}
// Tests are a test-bootstrap L0 suite with a main(), not a JUnit discovery run. (Jackson stays
// an `implementation` dependency: ReportCodec uses it in the shipped library, not in the tests.)
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.kotlin.microbenchmark.MicrobenchmarkTestKt")
    outputs.upToDateWhen { false }
}
application { mainClass.set("com.codingadventures.kotlin.microbenchmark.ArrayMicrobenchmark") }
tasks.test { enabled = false; dependsOn(runTests) }
jacoco { toolVersion = "0.8.12" }

// Attach the JaCoCo agent to the JavaExec run (the `test` task no longer runs
// anything, so the default jacoco hook on it would record nothing).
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
    violationRules { rule { limit { counter = "INSTRUCTION"; value = "COVEREDRATIO"; minimum = "0.95".toBigDecimal() } } }
}
tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification) }
publishing { publications { create<MavenPublication>("library") { from(components["java"]); artifactId = "microbenchmark-kt" } } }
