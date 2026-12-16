// Build configuration for silicon-rust-java — JNI wrapper for the silicon
// simulation Rust crates.
//
// Tests require the Rust cdylib to be built first:
//   cargo build --manifest-path ../../rust/Cargo.toml -p silicon-rust-jni --release
//
// The BUILD script runs that command before invoking `gradle test check`.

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
}

// The suite runs on test-bootstrap's L0 runner via a plain JavaExec.
val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.silicon.SiliconSimTest")
    outputs.upToDateWhen { false }
    // Point the JVM's native library search path at the Rust release build.
    // The executor runs BUILD scripts from the package directory, so
    // projectDir = code/packages/java/silicon-rust-java and
    // projectDir.parentFile.parentFile = code/packages.
    // The Rust workspace builds into code/packages/rust/target/release.
    val rustReleaseDir = projectDir.parentFile.parentFile
        .resolve("rust/target/release")
        .absolutePath
    jvmArgs("-Djava.library.path=$rustReleaseDir")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
