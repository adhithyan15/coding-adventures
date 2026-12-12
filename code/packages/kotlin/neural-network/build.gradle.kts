import org.jetbrains.kotlin.gradle.dsl.JvmTarget

layout.buildDirectory = file("gradle-build")

group = "com.codingadventures"
version = "0.1.0"

plugins {
    kotlin("jvm") version "2.1.20"
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

kotlin {
    compilerOptions { jvmTarget = JvmTarget.JVM_21 }
}

repositories { mavenCentral() }

dependencies {
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.neuralnetwork.NeuralNetworkTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
