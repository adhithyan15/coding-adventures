layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.1.0"

repositories { mavenCentral() }

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
    options.encoding = "UTF-8"
}

val runTests = tasks.register<JavaExec>("runTests") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.gradientdescent.GradientDescentTest")
    outputs.upToDateWhen { false }
    finalizedBy(tasks.jacocoTestReport)
}

tasks.test {
    enabled = false
    dependsOn(runTests)
    finalizedBy(tasks.jacocoTestReport)
}

jacoco { toolVersion = "0.8.12" }

jacoco.applyTo(runTests.get())

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile)
    reports {
        xml.required.set(true)
        html.required.set(true)
    }
}

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData.setFrom(runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile)
    violationRules {
        rule {
            limit {
                counter = "INSTRUCTION"
                value = "COVEREDRATIO"
                minimum = "0.95".toBigDecimal()
            }
            limit {
                counter = "BRANCH"
                value = "COVEREDRATIO"
                minimum = "0.95".toBigDecimal()
            }
        }
    }
}

tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification) }
