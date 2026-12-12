package com.codingadventures.clibuilder

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.nio.file.Files
import java.nio.file.Path
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = CliBuilderTest()

    add(suite, "validatesMinimalSpec", t::validatesMinimalSpec)
    add(suite, "parsesCountFlagsAndExplicitFlags", t::parsesCountFlagsAndExplicitFlags)
    add(suite, "supportsDefaultWhenPresentForEnumFlags", t::supportsDefaultWhenPresentForEnumFlags)
    add(suite, "resolvesVariadicArgumentsWithLastWins", t::resolvesVariadicArgumentsWithLastWins)
    add(suite, "returnsHelpAndVersionResults", t::returnsHelpAndVersionResults)
    add(suite, "inheritsParentCommandFlagsForNestedCommands", t::inheritsParentCommandFlagsForNestedCommands)
    add(suite, "reportsConflictingFlags", t::reportsConflictingFlags)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

private inline fun <reified E : Throwable> expectThrows(action: () -> Unit): E {
    try {
        action()
    } catch (caught: Throwable) {
        if (caught is E) {
            return caught
        }
        throw BootstrapAssertionError("expected ${E::class.java.name}, got ${caught::class.java.name}")
    }
    throw BootstrapAssertionError("expected ${E::class.java.name}, but action returned normally")
}

class CliBuilderTest {
    fun validatesMinimalSpec() {
        val path = writeSpec(
            """
            {
              "cli_builder_spec_version": "1.0",
              "name": "echo",
              "description": "Display text",
              "flags": [],
              "arguments": [
                {
                  "id": "text",
                  "name": "TEXT",
                  "description": "Text to display",
                  "type": "string",
                  "required": false,
                  "variadic": true,
                  "variadic_min": 0
                }
              ],
              "commands": []
            }
            """.trimIndent()
        )

        val result = CliBuilder.validateSpec(path)
        expect(result.valid).toBeTrue()
        expect(result.errors).toBe(emptyList<Any>())
    }

    fun parsesCountFlagsAndExplicitFlags() {
        val outcome = parse(
            """
            {
              "cli_builder_spec_version": "1.0",
              "name": "myapp",
              "description": "App with count flag",
              "version": "1.0.0",
              "flags": [
                {
                  "id": "verbose",
                  "short": "v",
                  "long": "verbose",
                  "description": "Increase verbosity",
                  "type": "count"
                },
                {
                  "id": "quiet",
                  "short": "q",
                  "long": "quiet",
                  "description": "Suppress output",
                  "type": "boolean"
                }
              ],
              "arguments": [],
              "commands": []
            }
            """.trimIndent(),
            "myapp",
            "-vqv",
        )

        expect(outcome).toBeInstanceOf<ParseResult>()
        val result = outcome as ParseResult
        expect(result.flags["verbose"]).toBe(2L)
        expect(result.flags["quiet"]).toBe(true)
        expect(result.explicitFlags).toBe(listOf("verbose", "quiet", "verbose"))
    }

    fun supportsDefaultWhenPresentForEnumFlags() {
        val outcome = parse(
            """
            {
              "cli_builder_spec_version": "1.0",
              "name": "myapp",
              "description": "App with enum optional value",
              "flags": [
                {
                  "id": "color",
                  "long": "color",
                  "description": "Colorize output",
                  "type": "enum",
                  "enum_values": ["always", "never", "auto"],
                  "default_when_present": "always",
                  "default": "auto"
                }
              ],
              "arguments": [
                {
                  "id": "file",
                  "display_name": "FILE",
                  "description": "Input file",
                  "type": "string",
                  "required": false
                }
              ],
              "commands": []
            }
            """.trimIndent(),
            "myapp",
            "--color",
            "file.txt",
        )

        expect(outcome).toBeInstanceOf<ParseResult>()
        val result = outcome as ParseResult
        expect(result.flags["color"]).toBe("always")
        expect(result.arguments["file"]).toBe("file.txt")
    }

    fun resolvesVariadicArgumentsWithLastWins() {
        val outcome = parse(
            """
            {
              "cli_builder_spec_version": "1.0",
              "name": "cp",
              "description": "Copy files",
              "flags": [],
              "arguments": [
                {
                  "id": "source",
                  "name": "SOURCE",
                  "description": "Source file(s)",
                  "type": "string",
                  "required": true,
                  "variadic": true,
                  "variadic_min": 1
                },
                {
                  "id": "dest",
                  "name": "DEST",
                  "description": "Destination",
                  "type": "string",
                  "required": true
                }
              ],
              "commands": []
            }
            """.trimIndent(),
            "cp",
            "a.txt",
            "b.txt",
            "/dest",
        )

        expect(outcome).toBeInstanceOf<ParseResult>()
        val result = outcome as ParseResult
        expect(result.arguments["source"]).toBe(listOf("a.txt", "b.txt"))
        expect(result.arguments["dest"]).toBe("/dest")
    }

    fun returnsHelpAndVersionResults() {
        val spec = """
            {
              "cli_builder_spec_version": "1.0",
              "name": "tool",
              "description": "A tool",
              "version": "2.0.0",
              "flags": [
                {
                  "id": "verbose",
                  "long": "verbose",
                  "description": "Verbose output",
                  "type": "boolean"
                }
              ],
              "arguments": [],
              "commands": []
            }
        """.trimIndent()

        val help = parse(spec, "tool", "--help")
        val version = parse(spec, "tool", "--version")

        expect(help).toBeInstanceOf<HelpResult>()
        val helpResult = help as HelpResult
        expect(helpResult.text).toContain("USAGE")
        expect(version).toBeInstanceOf<VersionResult>()
        val versionResult = version as VersionResult
        expect(versionResult.version).toBe("2.0.0")
    }

    fun inheritsParentCommandFlagsForNestedCommands() {
        val outcome = parse(
            """
            {
              "cli_builder_spec_version": "1.0",
              "name": "git",
              "description": "Version control",
              "flags": [],
              "arguments": [],
              "commands": [
                {
                  "id": "remote",
                  "name": "remote",
                  "description": "Manage remotes",
                  "flags": [
                    {
                      "id": "dry-run",
                      "long": "dry-run",
                      "description": "Do not apply changes",
                      "type": "boolean"
                    }
                  ],
                  "arguments": [],
                  "commands": [
                    {
                      "id": "add",
                      "name": "add",
                      "description": "Add a remote",
                      "flags": [],
                      "arguments": [
                        {
                          "id": "name",
                          "name": "NAME",
                          "description": "Remote name",
                          "type": "string"
                        }
                      ],
                      "commands": []
                    }
                  ]
                }
              ]
            }
            """.trimIndent(),
            "git",
            "remote",
            "add",
            "--dry-run",
            "origin",
        )

        expect(outcome).toBeInstanceOf<ParseResult>()
        val result = outcome as ParseResult
        expect(result.flags["dry-run"]).toBe(true)
        expect(result.arguments["name"]).toBe("origin")
        expect(result.commandPath).toBe(listOf("git", "remote", "add"))
    }

    fun reportsConflictingFlags() {
        val error = expectThrows<ParseErrors> {
            parse(
                """
                {
                  "cli_builder_spec_version": "1.0",
                  "name": "echo",
                  "description": "Display text",
                  "flags": [
                    {
                      "id": "enable-escapes",
                      "short": "e",
                      "long": "enable-escapes",
                      "description": "Enable escapes",
                      "type": "boolean",
                      "conflicts_with": ["disable-escapes"]
                    },
                    {
                      "id": "disable-escapes",
                      "short": "E",
                      "long": "disable-escapes",
                      "description": "Disable escapes",
                      "type": "boolean",
                      "conflicts_with": ["enable-escapes"]
                    }
                  ],
                  "arguments": [],
                  "commands": []
                }
                """.trimIndent(),
                "echo",
                "-e",
                "-E",
            )
        }
        expect(error.errors.size).toBe(1)
        expect(error.errors.first().errorType).toBe("conflicting_flags")
    }

    private fun parse(specJson: String, vararg argv: String): ParseOutcome {
        val specPath = writeSpec(specJson)
        return Parser(specPath, argv.toList()).parse()
    }

    private fun writeSpec(specJson: String): Path {
        val path = Files.createTempFile("cli-builder-", ".json")
        Files.writeString(path, specJson)
        return path
    }
}
