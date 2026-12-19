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
    options.encoding = "UTF-8"
}

tasks.named<JavaCompile>("compileJava") {
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

jacoco {
    toolVersion = "0.8.14"
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.historicalweb.HistoricalWebAssuranceTest")
    outputs.upToDateWhen { false }
}

jacoco.applyTo(runTests.get())
runTests.configure {
    extensions.configure<JacocoTaskExtension> {
        destinationFile = layout.buildDirectory.file("jacoco/runTests.exec").get().asFile
    }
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

val jacocoRunTestsCoverageVerification = tasks.register<JacocoCoverageVerification>(
    "jacocoRunTestsCoverageVerification"
) {
    group = "verification"
    dependsOn(jacocoRunTestsReport)
    executionData(runTests)
    sourceDirectories.setFrom(sourceSets["main"].allSource.srcDirs)
    classDirectories.setFrom(sourceSets["main"].output)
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

tasks.named("check") {
    dependsOn(jacocoRunTestsCoverageVerification)
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

tasks.register<JavaExec>("parityAdapter") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.historicalweb.ParityAdapter")
    standardInput = System.`in`
}
