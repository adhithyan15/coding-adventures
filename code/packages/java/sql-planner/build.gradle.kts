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
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Run the TF01 test-bootstrap suite"
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.sqlplanner.SqlPlannerTest")
    outputs.upToDateWhen { false }
    finalizedBy(tasks.jacocoTestReport)
}
jacoco.applyTo(runTests.get())

tasks.test {
    enabled = false
    dependsOn(runTests)
}

jacoco {
    toolVersion = "0.8.12"
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(
        files(runTests.map { it.extensions.getByType(JacocoTaskExtension::class.java).destinationFile })
    )
    reports {
        xml.required.set(true)
        html.required.set(true)
    }
}

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData.setFrom(
        files(runTests.map { it.extensions.getByType(JacocoTaskExtension::class.java).destinationFile })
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
