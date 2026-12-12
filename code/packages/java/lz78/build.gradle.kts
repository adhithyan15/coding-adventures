import org.gradle.testing.jacoco.plugins.JacocoTaskExtension

layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.1.0"

repositories { mavenCentral() }

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
    options.encoding = "UTF-8"
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.lz78.Lz78Test")
    outputs.upToDateWhen { false }
    finalizedBy(tasks.jacocoTestReport)
}

jacoco {
    toolVersion = "0.8.12"
    applyTo(runTests.get())
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(runTests.get().extensions.getByType(JacocoTaskExtension::class.java).destinationFile)
    reports { xml.required.set(true); html.required.set(true) }
}

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData.setFrom(runTests.get().extensions.getByType(JacocoTaskExtension::class.java).destinationFile)
    violationRules { rule { limit { counter = "LINE"; value = "COVEREDRATIO"; minimum = "0.95".toBigDecimal() } } }
}

tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification) }
