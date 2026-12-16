layout.buildDirectory = file("gradle-build")

group = "com.codingadventures"
version = "0.1.0"

plugins {
    `java-library`
}

dependencies {
    implementation("com.codingadventures:neural-network:0.1.0")
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.neuralgraphvm.NeuralGraphVMTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
