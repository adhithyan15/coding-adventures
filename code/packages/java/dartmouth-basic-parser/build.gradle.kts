import org.gradle.testing.jacoco.plugins.JacocoTaskExtension

layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
    jacoco
}

group = "com.codingadventures"
version = "0.1.0"

repositories {
    mavenCentral()
}

sourceSets {
    named("main") {
        resources.srcDir("../../../grammars/dartmouth_basic")
        resources.include("dartmouth_basic.grammar")
    }
}

tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

dependencies {
    api("com.codingadventures:grammar-tools")
    api("com.codingadventures:lexer")
    api("com.codingadventures:parser")
    api("com.codingadventures:dartmouth-basic-lexer")
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.dartmouthbasicparser.DartmouthBasicParserTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

jacoco {
    toolVersion = "0.8.14"
}

jacoco.applyTo(runTests.get())
runTests.configure {
    extensions.configure<JacocoTaskExtension> {
        destinationFile = layout.buildDirectory.file("jacoco/runTests.exec").get().asFile
    }
}

tasks.jacocoTestReport {
    dependsOn(runTests)
    executionData(runTests)
    reports { xml.required.set(true); html.required.set(true) }
}

tasks.jacocoTestCoverageVerification {
    dependsOn(tasks.jacocoTestReport)
    executionData(runTests)
    executionData.setFrom(runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile)
    violationRules {
        rule {
            limit {
                counter = "LINE"
                value = "COVEREDRATIO"
                minimum = "0.95".toBigDecimal()
            }
        }
    }
}

tasks.named("check") {
    dependsOn(tasks.jacocoTestCoverageVerification)
}
