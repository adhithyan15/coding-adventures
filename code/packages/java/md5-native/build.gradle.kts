// Java md5 native binding — JNI over the Rust `md5_native_jni` cdylib.
// Build the cdylib first:
//   cargo build --manifest-path ../../rust/Cargo.toml -p md5-native-jni --release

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
}

dependencies {
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.md5native.Md5NativeTest")
    val rustReleaseDir = projectDir.parentFile.parentFile
        .resolve("rust/target/release")
        .absolutePath
    jvmArgs("-Djava.library.path=$rustReleaseDir")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
