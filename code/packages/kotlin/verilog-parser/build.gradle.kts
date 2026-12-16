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

sourceSets {
    named("main") {
        resources.srcDir("../../../grammars/verilog")
        resources.include("verilog*.grammar")
    }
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
    api("com.codingadventures:grammar-tools")
    api("com.codingadventures:lexer")
    api("com.codingadventures:parser")
    api("com.codingadventures:verilog-lexer")
    testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
}

val runTests by tasks.registering(JavaExec::class) {
    dependsOn(tasks.testClasses)
    outputs.upToDateWhen { false }
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.verilogparser.VerilogParserTestKt")
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
