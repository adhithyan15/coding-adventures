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
}

dependencies {
    implementation(files("../sql-planner/gradle-build/libs/coding-adventures-sql-planner-0.1.0.jar"))
    implementation(files("../sql-optimizer/gradle-build/libs/coding-adventures-sql-optimizer-0.1.0.jar"))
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
    mainClass.set("com.codingadventures.sqlcodegen.SqlCodegenTest")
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
