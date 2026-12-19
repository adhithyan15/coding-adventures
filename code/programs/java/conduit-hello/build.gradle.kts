// Demo program for the Java Conduit framework — an 8-route Sinatra-style app.
//
// Depends on the `conduit` package via a Gradle composite build (see
// settings.gradle.kts). Tests require the Rust cdylib built first:
//
//   cargo build --manifest-path ../../../packages/rust/Cargo.toml -p conduit-jni --release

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

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    implementation("com.codingadventures:conduit")
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

application {
    mainClass.set("com.codingadventures.conduithello.ConduitHello")
}

// java.library.path must point at the Rust release output so the cdylib loads.
// projectDir = code/programs/java/conduit-hello; up three = code; then
// packages/rust/target/release.
val rustReleaseDir = projectDir.parentFile.parentFile.parentFile
    .resolve("packages/rust/target/release")
    .absolutePath

// The suite runs on test-bootstrap's L0 runner via a plain JavaExec.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.conduithello.ConduitHelloTest")
    outputs.upToDateWhen { false }
    jvmArgs("-Djava.library.path=$rustReleaseDir")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

tasks.named<JavaExec>("run") {
    jvmArgs("-Djava.library.path=$rustReleaseDir")
}
