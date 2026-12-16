import org.gradle.testing.jacoco.plugins.JacocoTaskExtension
import org.gradle.testing.jacoco.tasks.JacocoCoverageVerification
import org.gradle.testing.jacoco.tasks.JacocoReport

// build.gradle.kts — Gradle build for the Java SQL VM.
//
// IMPORTANT: `layout.buildDirectory` MUST come before the `plugins` block on
// case-insensitive filesystems (macOS, Windows).  If the default `build/`
// directory were used, Gradle would collide with the `BUILD` file at the same
// path, potentially deleting it mid-execution (lesson #48 in lessons.md).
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

// Force Java 21 throughout so that sealed interfaces and record patterns
// (used heavily in SqlCodegen.Instruction) compile correctly.
tasks.withType<JavaCompile> {
    sourceCompatibility = "21"
    targetCompatibility = "21"
    options.release.set(21)
}

dependencies {
    // Sibling package JARs are consumed via pre-built file references.
    // The BUILD script builds them in leaf-to-root order before `gradle test`.
    //
    // sql-backend   — Backend abstract class, InMemoryBackend, Row, RowIterator, Cursor
    // sql-planner   — ColumnDef (referenced transitively by CreateTable instruction)
    // sql-optimizer — OptimizedPlan (referenced transitively by Program)
    // sql-codegen   — Program, Instruction hierarchy, AggFunc, BinaryOpCode, …
    implementation(files("../sql-backend/gradle-build/libs/sql-backend-0.1.0.jar"))
    implementation(files("../sql-planner/gradle-build/libs/coding-adventures-sql-planner-0.1.0.jar"))
    implementation(files("../sql-optimizer/gradle-build/libs/coding-adventures-sql-optimizer-0.1.0.jar"))
    implementation(files("../sql-codegen/gradle-build/libs/coding-adventures-sql-codegen-0.1.0.jar"))

    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

jacoco {
    toolVersion = "0.8.12"
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.sqlvm.SqlVmTest")
    outputs.upToDateWhen { false }
}

// Coverage is measured on the runTests JavaExec (the suite's real runner),
// not on the disabled Gradle `test` task.
jacoco.applyTo(runTests.get())
runTests.configure {
    extensions.configure<JacocoTaskExtension> {
        destinationFile = layout.buildDirectory.file("jacoco/runTests.exec").get().asFile
    }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}

val jacocoRunTestsReport = tasks.register<JacocoReport>("jacocoRunTestsReport") {
    group = "verification"
    dependsOn(runTests)
    executionData(runTests)
    sourceSets(sourceSets["main"])
    classDirectories.setFrom(sourceSets["main"].output)
    reports {
        xml.required.set(true)
        html.required.set(true)
    }
}

val jacocoRunTestsCoverageVerification = tasks.register<JacocoCoverageVerification>(
    "jacocoRunTestsCoverageVerification"
) {
    group = "verification"
    dependsOn(jacocoRunTestsReport)
    executionData(runTests)
    sourceDirectories.setFrom(sourceSets["main"].allSource.srcDirs)
    classDirectories.setFrom(sourceSets["main"].output)
    violationRules {
        rule {
            limit {
                counter = "LINE"
                value = "COVEREDRATIO"
                minimum = "0.80".toBigDecimal()
            }
        }
    }
}

tasks.named("check") {
    dependsOn(jacocoRunTestsCoverageVerification)
}
