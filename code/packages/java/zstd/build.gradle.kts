import org.gradle.testing.jacoco.plugins.JacocoTaskExtension
import org.gradle.testing.jacoco.tasks.JacocoCoverageVerification
import org.gradle.testing.jacoco.tasks.JacocoReport
import org.gradle.api.tasks.JavaExec

layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.1.2"

repositories {
    mavenCentral()
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    api("com.codingadventures:lzss")
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

jacoco {
    toolVersion = "0.8.12"
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.zstd.ZstdTest")
    // One test (testDecompressRejectsOversizedMultiBlockExpansion) legitimately
    // accumulates output close to Zstd.MAX_OUTPUT (256 MB) before the
    // decompression-bomb guard fires on the block that tips it over; that is
    // the guard doing its job, not a leak, but it needs real heap to get
    // there. The default JVM heap is too small for that single test, so give
    // the runner 2 GB (covers the ~256-400 MB peak plus JVM overhead).
    maxHeapSize = "2g"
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
                minimum = "0.80".toBigDecimal()
            }
        }
    }
}

tasks.named("check") {
    dependsOn(jacocoRunTestsCoverageVerification)
}
