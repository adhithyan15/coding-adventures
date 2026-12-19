import org.gradle.testing.jacoco.plugins.JacocoTaskExtension

layout.buildDirectory = file("gradle-build")
plugins { java; `java-library`; application; jacoco; `maven-publish` }
group = "com.codingadventures"
version = "0.1.0"
repositories { mavenCentral() }
java { toolchain { languageVersion.set(JavaLanguageVersion.of(21)) } }
dependencies {
    api("com.codingadventures:rank-statistics:0.1.0")
    implementation("com.codingadventures:json-value:0.1.0")
    // Tests run on our own test-bootstrap (no JUnit) and build and inspect reports with the
    // in-repo json-value package (no Jackson); json-value is already an implementation dependency.
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}
application { mainClass.set("com.codingadventures.microbenchmark.ArrayMicrobenchmark") }

// Tests are a test-bootstrap L0 suite with a main(), not a JUnit discovery run: MicrobenchmarkTest.main
// builds one Suite from every test class.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.microbenchmark.MicrobenchmarkTest")
    outputs.upToDateWhen { false }
}
tasks.test { enabled = false; dependsOn(runTests) }
jacoco { toolVersion = "0.8.12" }
// Attach the JaCoCo agent to the JavaExec run (the `test` task no longer runs anything, so the
// default jacoco hook on it would record nothing).
jacoco.applyTo(runTests.get())
runTests.configure {
    extensions.configure<JacocoTaskExtension> {
        destinationFile = layout.buildDirectory.file("jacoco/runTests.exec").get().asFile
    }
}
tasks.jacocoTestReport { dependsOn(runTests); executionData(runTests); reports { xml.required.set(true); html.required.set(true) } }
tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData(runTests)
    executionData.setFrom(runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile)
    violationRules { rule { limit { counter = "INSTRUCTION"; value = "COVEREDRATIO"; minimum = "0.95".toBigDecimal() } } }
}
tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification) }
publishing { publications { create<MavenPublication>("library") { from(components["java"]); artifactId = "microbenchmark" } } }
