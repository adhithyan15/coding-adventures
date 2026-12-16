// Build configuration for the Java sha256 native binding.
//
// A thin JNI layer over the Rust `sha256_native_jni` cdylib, which wraps the
// pure-Rust `coding_adventures_sha256` crate. The cdylib must be built first:
//
//   cargo build --manifest-path ../../rust/Cargo.toml -p sha256-native-jni --release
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
    mainClass.set("com.codingadventures.sha256native.Sha256NativeTest")
    outputs.upToDateWhen { false }

    // Point the JVM's native library search path at the Rust release build.
    // projectDir = code/packages/java/sha256-native, so its parent's parent is
    // code/packages, and the Rust workspace builds into rust/target/release.
    val rustReleaseDir = projectDir.parentFile.parentFile
        .resolve("rust/target/release")
        .absolutePath
    jvmArgs("-Djava.library.path=$rustReleaseDir")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
