layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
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
    api("com.codingadventures:hash-map")
    api("com.codingadventures:hash-set")
    api("com.codingadventures:heap")
    api("com.codingadventures:hyperloglog")
    api("com.codingadventures:in-memory-data-store-protocol")
    api("com.codingadventures:radix-tree")
    api("com.codingadventures:skip-list")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.inmemorydatastoreengine.DataStoreEngineTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
