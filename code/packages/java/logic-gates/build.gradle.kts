layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.2.1"

repositories {
    mavenCentral()
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
    options.encoding = "UTF-8"
}

dependencies {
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
    mainClass.set("com.codingadventures.logicgates.LogicGatesTest")
    outputs.upToDateWhen { false }
    finalizedBy(tasks.jacocoTestReport)
}

jacoco.applyTo(runTests.get())

tasks.test {
    enabled = false
    dependsOn(runTests)
    finalizedBy(tasks.jacocoTestReport)
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile)
    reports {
        xml.required = true
        html.required = true
    }
    finalizedBy(tasks.jacocoTestCoverageVerification)
}

// Coverage gate: line coverage of the package must be >= 95%.
// `gradle test` runs tests, then the report, then this verification, so the
// BUILD command (`gradle test`) fails if coverage drops.
tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData.setFrom(runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile)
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

tasks.check {
    dependsOn(tasks.jacocoTestCoverageVerification)
}
