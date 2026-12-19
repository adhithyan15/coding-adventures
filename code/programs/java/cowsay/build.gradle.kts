// cowsay — routed through paint-vm-ascii (Java port). See
// code/specs/cowsay-paintvm-pipeline.md for the full design rationale.

layout.buildDirectory = file("gradle-build")

plugins {
    java
    application
}

group = "com.codingadventures"
version = "0.1.0"

repositories {
    mavenCentral()
}

dependencies {
    implementation("com.codingadventures:cli-builder")
    implementation("com.codingadventures:paint-instructions")
    implementation("com.codingadventures:paint-vm-ascii")

    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

application {
    mainClass.set("com.codingadventures.cowsay.Main")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.cowsay.CowsayTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
