package com.codingadventures.clibuilder;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

public final class CliBuilderTest {

    private CliBuilderTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "validatesMinimalSpec", CliBuilderTest::validatesMinimalSpec);
        test(suite, "parsesCountFlagsAndExplicitFlags", CliBuilderTest::parsesCountFlagsAndExplicitFlags);
        test(suite, "supportsDefaultWhenPresentForEnumFlags", CliBuilderTest::supportsDefaultWhenPresentForEnumFlags);
        test(suite, "resolvesVariadicArgumentsWithLastWins", CliBuilderTest::resolvesVariadicArgumentsWithLastWins);
        test(suite, "returnsHelpAndVersionResults", CliBuilderTest::returnsHelpAndVersionResults);
        test(suite, "inheritsParentCommandFlagsForNestedCommands", CliBuilderTest::inheritsParentCommandFlagsForNestedCommands);
        test(suite, "reportsConflictingFlags", CliBuilderTest::reportsConflictingFlags);
        test(suite, "rejectsNumbersOutsideTheirRange", CliBuilderTest::rejectsNumbersOutsideTheirRange);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    private static <T extends Throwable> T expectThrows(Class<T> type, Expect.ThrowingRunnable action) {
        Throwable caught = null;
        try {
            action.run();
        } catch (Throwable t) {
            caught = t;
        }
        if (caught == null) {
            throw new BootstrapAssertionError("expected " + type.getName() + ", nothing thrown");
        }
        if (!type.isInstance(caught)) {
            throw new BootstrapAssertionError(
                    "expected " + type.getName() + ", got " + caught.getClass().getName());
        }
        return type.cast(caught);
    }

    static void validatesMinimalSpec() throws IOException {
        var path = writeSpec("""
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
                """);

        var result = CliBuilder.validateSpec(path);
        expect(result.valid()).toBeTrue();
        expect(result.errors()).toBe(List.of());
    }

    static void parsesCountFlagsAndExplicitFlags() throws IOException {
        ParseOutcome outcome = parse("""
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
                """, "myapp", "-vqv");

        expect(outcome).toBeInstanceOf(ParseResult.class);
        ParseResult result = (ParseResult) outcome;
        expect(result.flags().get("verbose")).toBe(2L);
        expect(result.flags().get("quiet")).toBe(Boolean.TRUE);
        expect(result.explicitFlags()).toBe(List.of("verbose", "quiet", "verbose"));
    }

    static void supportsDefaultWhenPresentForEnumFlags() throws IOException {
        ParseOutcome outcome = parse("""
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
                """, "myapp", "--color", "file.txt");

        expect(outcome).toBeInstanceOf(ParseResult.class);
        ParseResult result = (ParseResult) outcome;
        expect(result.flags().get("color")).toBe("always");
        expect(result.arguments().get("file")).toBe("file.txt");
    }

    static void resolvesVariadicArgumentsWithLastWins() throws IOException {
        ParseOutcome outcome = parse("""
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
                """, "cp", "a.txt", "b.txt", "/dest");

        expect(outcome).toBeInstanceOf(ParseResult.class);
        ParseResult result = (ParseResult) outcome;
        expect(result.arguments().get("source")).toBe(List.of("a.txt", "b.txt"));
        expect(result.arguments().get("dest")).toBe("/dest");
    }

    static void returnsHelpAndVersionResults() throws IOException {
        String spec = """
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
                """;

        ParseOutcome help = parse(spec, "tool", "--help");
        ParseOutcome version = parse(spec, "tool", "--version");

        expect(help).toBeInstanceOf(HelpResult.class);
        HelpResult helpResult = (HelpResult) help;
        expect(helpResult.text()).toContain("USAGE");
        expect(version).toBeInstanceOf(VersionResult.class);
        VersionResult versionResult = (VersionResult) version;
        expect(versionResult.version()).toBe("2.0.0");
    }

    static void inheritsParentCommandFlagsForNestedCommands() throws IOException {
        ParseOutcome outcome = parse("""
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
                """, "git", "remote", "add", "--dry-run", "origin");

        expect(outcome).toBeInstanceOf(ParseResult.class);
        ParseResult result = (ParseResult) outcome;
        expect(result.flags().get("dry-run")).toBe(Boolean.TRUE);
        expect(result.arguments().get("name")).toBe("origin");
        expect(result.commandPath()).toBe(List.of("git", "remote", "add"));
    }

    private static String specWithArgument(String extraArgumentFields, String flagDefault) {
        return "{\"cli_builder_spec_version\":\"1.0\",\"name\":\"x\",\"description\":\"d\","
                + "\"flags\":[{\"id\":\"f\",\"long\":\"f\",\"description\":\"d\",\"type\":\"integer\""
                + flagDefault + "}],"
                + "\"arguments\":[{\"id\":\"a\",\"name\":\"A\",\"description\":\"d\",\"type\":\"string\","
                + "\"variadic\":true" + extraArgumentFields + "}]}";
    }

    static void rejectsNumbersOutsideTheirRange() {
        SpecLoader loader = new SpecLoader();
        // In range: accepted, including the exact int and long limits and numeric strings.
        var ok = loader.loadString(specWithArgument(",\"variadic_min\":\"2\",\"variadic_max\":2147483647",
                ",\"default\":-9223372036854775808"));
        expect(ok.arguments().get(0).variadicMax()).toBe(2147483647);
        expect(ok.arguments().get(0).variadicMin()).toBe(2);
        expect(ok.flags().get(0).defaultValue()).toBe(Long.MIN_VALUE);
        // Out of range: refused instead of wrapping (4294967297 used to become 1) or saturating.
        for (String fields : List.of(
                ",\"variadic_max\":4294967297", ",\"variadic_max\":-2147483649", ",\"variadic_min\":2147483648",
                ",\"variadic_max\":1e10", ",\"variadic_max\":-1e10", ",\"variadic_max\":\"4294967297\"",
                ",\"variadic_max\":\"1e10\"", ",\"variadic_max\":\"NaN\"",
                ",\"variadic_max\":123456789012345678901234567890")) {
            SpecError error = expectThrows(SpecError.class, () -> loader.loadString(specWithArgument(fields, "")));
            expect(error.getMessage().contains("out of range for a 32-bit integer")).toBe(true);
        }
        // A numeric string has no length cap of its own: a million digits is refused
        // by length, fast, with a short message (BigInteger parsing is quadratic).
        String million = ",\"variadic_max\":\"" + "9".repeat(1_000_000) + "\"";
        long started = System.nanoTime();
        SpecError huge = expectThrows(SpecError.class, () -> loader.loadString(specWithArgument(million, "")));
        expect((System.nanoTime() - started) / 1_000_000 < 2_000).toBe(true);
        expect(huge.getMessage().length() < 200).toBe(true);
        // Leading zeros are not significant: still in range.
        expect(loader.loadString(specWithArgument(",\"variadic_max\":\"000000000000007\"", ""))
                .arguments().get(0).variadicMax()).toBe(7);
        // An unparseable string still falls back to the default, as before.
        expect(loader.loadString(specWithArgument(",\"variadic_max\":\"abc\"", "")).arguments().get(0).variadicMax()).toBe(0);
        for (String bigDefault : List.of(",\"default\":9223372036854775808", ",\"default\":-9223372036854775809")) {
            SpecError error = expectThrows(SpecError.class, () -> loader.loadString(specWithArgument("", bigDefault)));
            expect(error.getMessage().contains("out of range for a 64-bit integer")).toBe(true);
        }
    }

    static void reportsConflictingFlags() throws IOException {
        ParseErrors error = expectThrows(ParseErrors.class, () -> parse("""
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
                """, "echo", "-e", "-E"));

        expect(error.errors().size()).toBe(1);
        expect(error.errors().getFirst().errorType()).toBe("conflicting_flags");
    }

    private static ParseOutcome parse(String specJson, String... argv) throws IOException {
        Path specPath = writeSpec(specJson);
        return new Parser(specPath, List.of(argv)).parse();
    }

    private static Path writeSpec(String specJson) throws IOException {
        Path path = Files.createTempFile("cli-builder-", ".json");
        Files.writeString(path, specJson);
        return path;
    }
}
