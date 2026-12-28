layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
}

group = "com.codingadventures"
version = "0.1.0"

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
    options.encoding = "UTF-8"
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.graph.GraphTest")
    outputs.upToDateWhen { false }
}

val runIteratorTests = tasks.register<JavaExec>("runIteratorTests") {
    group = "verification"
    description = "Runs the lazy traversal iterator L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.graph.TraversalIteratorTest")
    outputs.upToDateWhen { false }
}

val runConcurrentTests = tasks.register<JavaExec>("runConcurrentTests") {
    group = "verification"
    description = "Runs bounded synchronized-owner history and snapshot checks."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.graph.ConcurrentGraphTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests, runIteratorTests, runConcurrentTests)
}
