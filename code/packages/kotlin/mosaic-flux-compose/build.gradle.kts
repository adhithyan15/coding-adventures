// build.gradle.kts — mosaic-flux-compose v0.1.0.
//
// Kotlin runtime for Mosaic UI's Jetpack Compose emitter.  Mirrors
// the API surface of mosaic-flux-react / html / webcomponent /
// swiftui in idiomatic Kotlin: interface MosaicAction with apply(),
// generic MosaicStore<S> exposing kotlinx.coroutines.flow.StateFlow<S>
// for fine-grained Compose `collectAsState` integration.

plugins {
    kotlin("jvm") version "2.1.20"
}

group = "org.mosaic.flux"
version = "0.1.0"

// Redirect Gradle's output directory away from "build/" because the
// repo's case-insensitive filesystem treats it as the same name as
// our required "BUILD" file (the build-tool script).  Using a
// dot-prefixed name also keeps gradle output out of git ls-files
// listings.
layout.buildDirectory.set(file(".gradle-out"))

repositories {
    mavenCentral()
}

dependencies {
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.9.0")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// Tests run on test-bootstrap's L0 runner (TAP v14), not JUnit.
val runTests by tasks.registering(JavaExec::class) {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("org.mosaic.flux.TestMainKt")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

kotlin {
    // test-bootstrap-kt is built for JVM 21, and Gradle refuses to resolve a
    // JVM-21 library for a JVM-17 consumer, so this package targets 21 too
    // (whatever JDK is available; no toolchain download).
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
    }
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}
