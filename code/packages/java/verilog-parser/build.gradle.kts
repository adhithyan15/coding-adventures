layout.buildDirectory = file("gradle-build")

plugins {
    java
    `java-library`
}

group = "com.codingadventures"
version = "0.1.0"

sourceSets {
    named("main") {
        resources.srcDir("../../../grammars/verilog")
        resources.include("verilog*.grammar")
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
    testImplementation("com.codingadventures:test-bootstrap:0.5.0")
}

val runTests = tasks.register<JavaExec>("runTests") {
    group = "verification"
    description = "Runs the test-bootstrap L0 suite."
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.codingadventures.verilogparser.VerilogParserTest")
    outputs.upToDateWhen { false }
}

tasks.test {
    enabled = false
    dependsOn(runTests)
}
