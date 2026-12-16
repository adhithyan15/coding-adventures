import org.jetbrains.kotlin.gradle.dsl.JvmTarget

layout.buildDirectory = file("gradle-build")

group = "com.codingadventures"
version = "0.1.0"

plugins { kotlin("jvm") version "2.1.20" }

java { sourceCompatibility = JavaVersion.VERSION_21; targetCompatibility = JavaVersion.VERSION_21 }
kotlin { compilerOptions { jvmTarget = JvmTarget.JVM_21 } }
repositories { mavenCentral() }
dependencies {
    implementation("com.codingadventures:neural-network:0.1.0")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}
val runTests by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.neuralgraphvm.NeuralGraphVMTestKt")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
