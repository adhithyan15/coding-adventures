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

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    api("com.codingadventures:hash-map")
    api("com.codingadventures:hash-set")
    api("com.codingadventures:heap")
    api("com.codingadventures:hyperloglog")
    api("com.codingadventures:in-memory-data-store-protocol")
    api("com.codingadventures:radix-tree")
    api("com.codingadventures:skip-list")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

val runTests by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.inmemorydatastoreengine.DataStoreEngineTestKt")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
