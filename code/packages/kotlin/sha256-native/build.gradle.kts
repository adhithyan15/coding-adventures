// Kotlin sha256 native binding — JNI over the Rust `sha256_native_jni` cdylib
// (the SAME cdylib used by java/sha256-native; no new Rust crate). Build it:
//   cargo build --manifest-path ../../rust/Cargo.toml -p sha256-native-jni --release

layout.buildDirectory = file("gradle-build")

plugins {
    kotlin("jvm") version "2.1.20"
    `java-library`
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

dependencies {
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// The suite runs on test-bootstrap's L0 runner via a plain JavaExec.
val runTests by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.sha256native.Sha256NativeTestKt")

    // Point the JVM's native library search path at the Rust release build.
    val rustReleaseDir = projectDir.parentFile.parentFile
        .resolve("rust/target/release")
        .absolutePath
    jvmArgs("-Djava.library.path=$rustReleaseDir")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
