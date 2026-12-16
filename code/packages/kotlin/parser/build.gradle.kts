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
    targetCompatibility = "21"
    sourceCompatibility = "21"
}

dependencies {
    implementation("com.codingadventures:grammar-tools")
    implementation("com.codingadventures:lexer")
    implementation("com.codingadventures:directed-graph")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

// The suite runs on test-bootstrap's L0 runner via a plain JavaExec.
val runTests by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.parser.ParserTestKt")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
