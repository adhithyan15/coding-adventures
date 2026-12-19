package codingadventures.unixhistory

import java.io.File

private fun normalizeFixtureValue(value: Any?): Any? = when (value) {
    is Number -> value.toLong()
    is Map<*, *> -> value.entries.associate { (key, item) -> key.toString() to normalizeFixtureValue(item) }
    is Iterable<*> -> value.map(::normalizeFixtureValue)
    else -> value
}

/**
 * Reads the canonical fixture outside the reusable Kotlin package.
 *
 * This file is compiled as test-only source of `code/packages/kotlin/unix-history-simulator`,
 * so it shares that package's test helpers (`FixtureNode`, a read-only cursor over the in-repo
 * `java/json-value` decoder, and the `assert*` helpers in `Check.kt`) instead of any
 * third-party JSON or test library.
 */
class FixtureReplayTest {
    fun `replays all canonical file read cases through the package API`() {
        val fixture = File("../../../specs/fixtures/historical-unix-v1/file-read.json")
        require(fixture.isFile) { "canonical HOS00 fixture is missing: ${fixture.path}" }
        val scenarios = FixtureNode.read(fixture.toPath())
        require(scenarios.size() == 9) { "expected nine canonical traces, got ${scenarios.size()}" }

        scenarios.forEach { scenario ->
            val command = scenario["command"].asText()
            val actual = runCommand(command)
            assertEquals(scenario["output"].asText(), actual["output"], command)
            val expectedEvents = scenario["events"].toNative()
            val actualEvents = actual["events"]
            assertEquals(normalizeFixtureValue(expectedEvents), normalizeFixtureValue(actualEvents), command)
        }
    }
}
