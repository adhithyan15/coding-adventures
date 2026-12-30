plugins {
    kotlin("jvm") version "2.3.21"
    application
}

dependencies {
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.11.0")
}

kotlin {
    jvmToolchain(21)
}

application {
    mainClass = "CheckButtonKt"
}
