import org.gradle.testing.jacoco.plugins.JacocoTaskExtension

    layout.buildDirectory = file("gradle-build")

    plugins {
        kotlin("jvm") version "2.1.20"
        `java-library`
        jacoco
    }

    group = "com.codingadventures"
    version = "0.1.0"

    repositories { mavenCentral() }

    tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile> {
        compilerOptions {
            jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_21)
        allWarningsAsErrors.set(true)
    }
    }

    tasks.withType<JavaCompile> {
        sourceCompatibility = "21"
        targetCompatibility = "21"
        options.release.set(21)
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

    dependencies {
        api("com.codingadventures:der-asn1")
        testImplementation("com.codingadventures:test-bootstrap-kt:0.2.0")
    testImplementation("com.codingadventures:json-value")
}

    // Tests are a test-bootstrap L0 suite with a main(), not a JUnit discovery run.
    val runTests = tasks.register<JavaExec>("runTests") {
        group = "verification"
        description = "Runs the test-bootstrap L0 suite."
        dependsOn(tasks.testClasses)
        classpath = sourceSets["test"].runtimeClasspath
        mainClass.set("com.codingadventures.x509extension.X509ExtensionTestKt")
        outputs.upToDateWhen { false }
    }

    tasks.test {
        enabled = false
        dependsOn(runTests)
    }

    jacoco { toolVersion = "0.8.12" }

    // Attach the JaCoCo agent to the JavaExec run (the `test` task no longer runs
    // anything, so the default jacoco hook on it would record nothing).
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

    tasks.named("check") { dependsOn(tasks.jacocoTestCoverageVerification) }
    