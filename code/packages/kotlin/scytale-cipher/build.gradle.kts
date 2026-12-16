layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.1.0"

repositories {
    mavenCentral()
}

tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
    }
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

val runTests by tasks.registering(JavaExec::class) {
    group = "verification"
    description = "Run the TF01 test-bootstrap suite"
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.scytalecipher.ScytaleCipherTestKt")
    finalizedBy(tasks.jacocoTestReport)
}
jacoco.applyTo(runTests.get())

tasks.test {
    enabled = false
    dependsOn(runTests)
}

jacoco {
    toolVersion = "0.8.13"
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData.setFrom(
        files(runTests.map { it.extensions.getByType(JacocoTaskExtension::class.java).destinationFile })
    )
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

tasks.check {
    dependsOn(tasks.jacocoTestCoverageVerification)
}
