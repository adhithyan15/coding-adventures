package com.codingadventures.buildtool;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.jsonvalue.JsonArray;
import com.codingadventures.jsonvalue.JsonNull;
import com.codingadventures.jsonvalue.JsonNumber;
import com.codingadventures.jsonvalue.JsonObject;
import com.codingadventures.jsonvalue.JsonString;
import com.codingadventures.jsonvalue.JsonValue;
import com.codingadventures.jsonvalue.JsonValues;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.stream.Stream;

/**
 * L0 suite for the build-tool core, run on the in-repo test-bootstrap harness
 * (TF01) with fixtures decoded by the in-repo json-value package, so the tests
 * need neither JUnit nor Jackson.
 */
public final class BuildToolCoreTest {
    private static final Set<String> EXPECTED_CASES = Set.of(
            "diff-selection/forced-package",
            "diff-selection/exact-build-fronts",
            "diff-selection/known-unmatched-near-build",
            "diff-selection/match-work-at-limit",
            "diff-selection/match-work-over-limit",
            "diff-selection/package-prefix",
            "diff-selection/repository-boundary-reverse-index",
            "diff-selection/shared-input-multiconsumer",
            "diff-selection/strict-glob-character-classes",
            "diff-selection/transitive-package-change",
            "diff-selection/unknown-path-all",
            "diff-selection/unknown-path-error",
            "graph/canonical-edge-order",
            "graph/chain",
            "graph/cycle",
            "graph/diamond",
            "graph/empty",
            "graph/isolated",
            "graph/multiple-components",
            "graph/partial-cycle-no-output");

    private BuildToolCoreTest() {}

    /** A test body; unlike {@link Runnable} it may throw checked exceptions. */
    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "consumesEverySharedGraphAndDiffFixture",
                BuildToolCoreTest::consumesEverySharedGraphAndDiffFixture);
        add(suite, "rejectsMalformedInputsBeforeEvaluation",
                BuildToolCoreTest::rejectsMalformedInputsBeforeEvaluation);
        add(suite, "coversEmptyPartialCycleGlobAndBoundaryEdges",
                BuildToolCoreTest::coversEmptyPartialCycleGlobAndBoundaryEdges);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                // Any other failure (for example an unreadable fixture) is a
                // failed test, not a pass: report it rather than swallow it.
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.toString());
            }
        });
    }

    /**
     * Runs {@code action}, requires it to throw IllegalArgumentException (the
     * equivalent of JUnit's assertThrows) and returns the exception so callers
     * can check the message.
     */
    private static IllegalArgumentException thrown(Body action) {
        try {
            action.run();
        } catch (IllegalArgumentException e) {
            return e;
        } catch (Exception e) {
            throw new BootstrapAssertionError("expected IllegalArgumentException, got " + e);
        }
        throw new BootstrapAssertionError("expected IllegalArgumentException, but nothing was thrown");
    }

    static void consumesEverySharedGraphAndDiffFixture() throws IOException {
        Path fixtureRoot = repositoryRoot().resolve("code/specs/fixtures/build-tool-v1");
        Set<String> seen = new HashSet<>();
        try (Stream<Path> paths = Files.list(fixtureRoot.resolve("cases"))) {
            for (Path path : paths.filter(file -> file.toString().endsWith(".json")).sorted().toList()) {
                Node fixture = readJson(path);
                String domain = fixture.path("domain").asText();
                if (!domain.equals("graph") && !domain.equals("diff_selection")) {
                    continue;
                }
                if (domain.equals("diff_selection")
                        && fixture.path("input").path("options").has("trigger_relations")) {
                    // This closed variant uses package-name strings rather than
                    // the legacy path-selection package records consumed here.
                    continue;
                }
                if (domain.equals("diff_selection")
                        && fixture.path("input").path("options").has("metadata_policy")) {
                    // The package_local metadata variant keeps root changelog,
                    // capability and evidence-data edits from reaching
                    // dependents. This core does not model that policy, so it
                    // skips the variant instead of replaying it as legacy selection.
                    continue;
                }
                seen.add(fixture.path("id").asText());
                if (domain.equals("graph")) {
                    assertGraphFixture(fixture);
                } else {
                    assertDiffFixture(fixture, fixtureRoot);
                }
            }
        }
        assertEquals(EXPECTED_CASES, seen);
    }

    static void rejectsMalformedInputsBeforeEvaluation() {
        thrown(() -> BuildToolCore.evaluateGraph(
                new BuildToolCore.GraphInput(
                        List.of("fixture/a"),
                        List.of(new BuildToolCore.Edge("fixture/a", "fixture/missing")))));
        thrown(() -> BuildToolCore.evaluateGraph(
                new BuildToolCore.GraphInput(List.of("fixture/a", "fixture/a"), List.of())));
        thrown(() -> BuildToolCore.evaluateGraph(
                new BuildToolCore.GraphInput(
                        List.of("fixture/a"), List.of(new BuildToolCore.Edge("fixture/a", "fixture/a")))));
        thrown(() -> BuildToolCore.evaluateGraph(
                new BuildToolCore.GraphInput(
                        List.of("fixture/a", "fixture/b"),
                        List.of(
                                new BuildToolCore.Edge("fixture/a", "fixture/b"),
                                new BuildToolCore.Edge("fixture/a", "fixture/b")))));

        BuildToolCore.RepositoryBoundary boundary = new BuildToolCore.RepositoryBoundary(
                1, "registry", List.of());
        BuildToolCore.DiffSelectionInput mismatched = new BuildToolCore.DiffSelectionInput(
                List.of(new BuildToolCore.PackageSpec(
                        "fixture/a", "a", BuildToolCore.SourceMode.PACKAGE_PREFIX, List.of())),
                List.of(), List.of(), BuildToolCore.UnknownPathPolicy.ERROR,
                List.of("a/file"), "0".repeat(64), boundary);
        IllegalArgumentException error = thrown(() -> BuildToolCore.evaluateDiffSelection(mismatched));
        assertEquals("DIFF_BOUNDARY_DIGEST_MISMATCH", error.getMessage());
        BuildToolCore.DiffSelectionInput oversized = new BuildToolCore.DiffSelectionInput(
                List.of(new BuildToolCore.PackageSpec(
                        "fixture/a", "a", BuildToolCore.SourceMode.STRICT_GLOBS, List.of("*"))),
                List.of(), List.of(), BuildToolCore.UnknownPathPolicy.ERROR,
                List.of("a/" + "x".repeat(100_000)), "", null);
        assertEquals(
                "DIFF_PATH_INVALID",
                thrown(() -> BuildToolCore.evaluateDiffSelection(oversized)).getMessage());
        BuildToolCore.DiffSelectionInput cycle = new BuildToolCore.DiffSelectionInput(
                List.of(
                        new BuildToolCore.PackageSpec(
                                "fixture/a", "a", BuildToolCore.SourceMode.PACKAGE_PREFIX, List.of()),
                        new BuildToolCore.PackageSpec(
                                "fixture/b", "b", BuildToolCore.SourceMode.PACKAGE_PREFIX, List.of())),
                List.of(
                        new BuildToolCore.Edge("fixture/a", "fixture/b"),
                        new BuildToolCore.Edge("fixture/b", "fixture/a")),
                List.of(), BuildToolCore.UnknownPathPolicy.ERROR, List.of("a/file"), "", null);
        assertEquals(
                "DIFF_EDGE_CYCLE",
                thrown(() -> BuildToolCore.evaluateDiffSelection(cycle)).getMessage());
        BuildToolCore.DiffSelectionInput collidingRoots = new BuildToolCore.DiffSelectionInput(
                List.of(
                        new BuildToolCore.PackageSpec(
                                "fixture/a", "straße", BuildToolCore.SourceMode.PACKAGE_PREFIX, List.of()),
                        new BuildToolCore.PackageSpec(
                                "fixture/b", "strasse", BuildToolCore.SourceMode.PACKAGE_PREFIX, List.of())),
                List.of(), List.of(), BuildToolCore.UnknownPathPolicy.ERROR, List.of("strasse/file"), "", null);
        assertEquals(
                "DIFF_PATH_INVALID",
                thrown(() -> BuildToolCore.evaluateDiffSelection(collidingRoots)).getMessage());
        BuildToolCore.DiffSelectionInput descendingGlob = new BuildToolCore.DiffSelectionInput(
                List.of(new BuildToolCore.PackageSpec(
                        "fixture/a", "a", BuildToolCore.SourceMode.STRICT_GLOBS, List.of("[z-a]"))),
                List.of(), List.of(), BuildToolCore.UnknownPathPolicy.ERROR, List.of("a/z"), "", null);
        assertEquals(
                "DIFF_GLOB_INVALID",
                thrown(() -> BuildToolCore.evaluateDiffSelection(descendingGlob)).getMessage());
    }

    static void coversEmptyPartialCycleGlobAndBoundaryEdges() {
        assertEquals(
                new BuildToolCore.GraphResult(List.of(), List.of(), ""),
                BuildToolCore.evaluateGraph(new BuildToolCore.GraphInput(List.of(), List.of())));
        BuildToolCore.GraphResult cycle = BuildToolCore.evaluateGraph(new BuildToolCore.GraphInput(
                List.of("fixture/free", "fixture/a", "fixture/b"),
                List.of(
                        new BuildToolCore.Edge("fixture/a", "fixture/b"),
                        new BuildToolCore.Edge("fixture/b", "fixture/a"))));
        assertEquals("GRAPH_CYCLE", cycle.errorCode());
        assertEquals(List.of(), cycle.levels());

        BuildToolCore.PackageSpec spec = new BuildToolCore.PackageSpec(
                "fixture/p", "p", BuildToolCore.SourceMode.STRICT_GLOBS,
                List.of("src/**/[a-c]*.txt", "literal["));
        BuildToolCore.DiffSelectionResult selected = BuildToolCore.evaluateDiffSelection(
                diffInput(spec, List.of("p/src/deep/bee.txt", "p/BUILD_debug", "p/BUILD")));
        assertEquals(List.of("fixture/p"), selected.changedPackages());
        BuildToolCore.DiffSelectionResult knownButUnmatched = BuildToolCore.evaluateDiffSelection(
                diffInput(spec, List.of("p/src/deep/x.bin")));
        assertEquals(List.of(), knownButUnmatched.changedPackages());
        BuildToolCore.DiffSelectionResult literalBracket = BuildToolCore.evaluateDiffSelection(
                diffInput(spec, List.of("p/literal[")));
        assertEquals(List.of("fixture/p"), literalBracket.changedPackages());
        BuildToolCore.PackageSpec bracketSpec = new BuildToolCore.PackageSpec(
                "fixture/p", "p", BuildToolCore.SourceMode.STRICT_GLOBS, List.of("[]]", "[!]]"));
        assertEquals(
                List.of("fixture/p"),
                BuildToolCore.evaluateDiffSelection(diffInput(bracketSpec, List.of("p/]"))).changedPackages());
        assertEquals(
                List.of("fixture/p"),
                BuildToolCore.evaluateDiffSelection(diffInput(bracketSpec, List.of("p/x"))).changedPackages());

        BuildToolCore.RepositoryBoundary escaped = new BuildToolCore.RepositoryBoundary(
                1,
                "line\nquote\"slash\\tab\t",
                List.of(new BuildToolCore.BoundaryRule(
                        "id", "origin",
                        new BuildToolCore.AppliesTo(List.of("p"), List.of(), List.of()),
                        List.of(new BuildToolCore.BoundaryInput("path", "role", "generated")),
                        "back\bform\freturn\r", "owner")));
        assertEquals(64, escaped.digest().length());
    }

    private static BuildToolCore.DiffSelectionInput diffInput(
            BuildToolCore.PackageSpec spec, List<String> changedPaths) {
        return new BuildToolCore.DiffSelectionInput(
                List.of(spec), List.of(), List.of(), BuildToolCore.UnknownPathPolicy.ERROR,
                changedPaths, "", null);
    }

    private static void assertGraphFixture(Node fixture) {
        Node options = fixture.path("input").path("options");
        BuildToolCore.GraphResult actual = BuildToolCore.evaluateGraph(new BuildToolCore.GraphInput(
                strings(options.path("packages")), edges(options.path("edges"))));
        Node expected = fixture.path("expected");
        if (expected.path("outcome").asText().equals("error")) {
            assertEquals(expected.path("diagnostics").get(0).path("code").asText(), actual.errorCode());
            assertEquals(List.of(), actual.edges());
            assertEquals(List.of(), actual.levels());
        } else {
            assertEquals("", actual.errorCode());
            assertEquals(edges(expected.path("result").path("edges")), actual.edges());
            assertEquals(nestedStrings(expected.path("result").path("levels")), actual.levels());
        }
    }

    private static void assertDiffFixture(Node fixture, Path fixtureRoot) throws IOException {
        Node options = fixture.path("input").path("options");
        String digest = options.path("boundary_sha256").asText("");
        BuildToolCore.RepositoryBoundary boundary = digest.isEmpty()
                ? null
                : boundary(readJson(fixtureRoot.resolve("repository-source-input-boundary.json")));
        BuildToolCore.DiffSelectionInput input = new BuildToolCore.DiffSelectionInput(
                packages(options.path("packages")),
                edges(options.path("edges")),
                strings(options.path("forced_packages")),
                BuildToolCore.UnknownPathPolicy.valueOf(options.path("unknown_path_policy").asText().toUpperCase()),
                strings(fixture.path("input").path("changed_paths")),
                digest,
                boundary);
        BuildToolCore.DiffSelectionResult actual = BuildToolCore.evaluateDiffSelection(input);
        Node expected = fixture.path("expected");
        if (expected.path("outcome").asText().equals("error")) {
            assertEquals(expected.path("diagnostics").get(0).path("code").asText(), actual.errorCode());
            assertEquals(List.of(), actual.changedPackages());
            assertEquals(List.of(), actual.affectedPackages());
            assertEquals(List.of(), actual.prerequisitePackages());
        } else {
            Node result = expected.path("result");
            assertEquals("", actual.errorCode());
            assertEquals(strings(result.path("changed_packages")), actual.changedPackages());
            assertEquals(strings(result.path("affected_packages")), actual.affectedPackages());
            assertEquals(strings(result.path("prerequisite_packages")), actual.prerequisitePackages());
        }
    }

    private static List<BuildToolCore.PackageSpec> packages(Node nodes) {
        List<BuildToolCore.PackageSpec> result = new ArrayList<>();
        for (Node node : nodes) {
            result.add(new BuildToolCore.PackageSpec(
                    node.path("name").asText(),
                    node.path("rel_path").asText(),
                    BuildToolCore.SourceMode.valueOf(node.path("source_mode").asText().toUpperCase()),
                    strings(node.path("source_globs"))));
        }
        return result;
    }

    private static BuildToolCore.RepositoryBoundary boundary(Node node) {
        List<BuildToolCore.BoundaryRule> rules = new ArrayList<>();
        for (Node rule : node.path("boundaries")) {
            Node applies = rule.path("applies_to");
            List<BuildToolCore.BoundaryInput> inputs = new ArrayList<>();
            for (Node input : rule.path("inputs")) {
                inputs.add(new BuildToolCore.BoundaryInput(
                        input.path("path").asText(), input.path("role").asText(),
                        input.path("generated_component").asText("")));
            }
            rules.add(new BuildToolCore.BoundaryRule(
                    rule.path("id").asText(), rule.path("input_origin").asText(),
                    new BuildToolCore.AppliesTo(
                            strings(applies.path("exact_roots")),
                            strings(applies.path("descendant_roots")),
                            strings(applies.path("excluded_roots"))),
                    inputs, rule.path("reason").asText(), rule.path("owner").asText()));
        }
        return new BuildToolCore.RepositoryBoundary(
                node.path("schema_version").asInt(),
                node.path("language_source_input_registry_sha256").asText(), rules);
    }

    private static List<String> strings(Node nodes) {
        List<String> result = new ArrayList<>();
        for (Node node : nodes) {
            result.add(node.asText());
        }
        return result;
    }

    private static List<List<String>> nestedStrings(Node nodes) {
        List<List<String>> result = new ArrayList<>();
        for (Node node : nodes) {
            result.add(strings(node));
        }
        return result;
    }

    private static List<BuildToolCore.Edge> edges(Node nodes) {
        List<BuildToolCore.Edge> result = new ArrayList<>();
        for (Node node : nodes) {
            result.add(new BuildToolCore.Edge(node.get(0).asText(), node.get(1).asText()));
        }
        return result;
    }

    private static Node readJson(Path path) throws IOException {
        return new Node(JsonValues.parse(Files.readString(path)));
    }

    /**
     * A read-only cursor over a decoded JSON document. A missing key or
     * out-of-range index yields an "absent" node (value == null) whose
     * {@code asText()} is the empty string, so chained {@code path(...)} calls
     * never fail midway; this is the small slice of tree-navigation the
     * fixtures need, built on the in-repo json-value types.
     */
    private record Node(JsonValue value) implements Iterable<Node> {
        Node path(String key) {
            return value instanceof JsonObject object ? new Node(object.get(key)) : new Node(null);
        }

        Node get(int index) {
            return value instanceof JsonArray array && index < array.elements().size()
                    ? new Node(array.elements().get(index))
                    : new Node(null);
        }

        boolean has(String key) {
            return value instanceof JsonObject object && object.pairs().containsKey(key);
        }

        String asText() {
            return asText("");
        }

        /** Scalar text, or {@code fallback} when the node is absent or null. */
        String asText(String fallback) {
            return switch (value) {
                case null -> fallback;
                case JsonNull ignored -> fallback;
                case JsonString string -> string.value();
                case JsonNumber number -> number.value().toString();
                default -> value.toString();
            };
        }

        int asInt() {
            return value instanceof JsonNumber number ? number.toBigInteger().intValueExact() : 0;
        }

        @Override
        public java.util.Iterator<Node> iterator() {
            List<Node> children = new ArrayList<>();
            if (value instanceof JsonArray array) {
                for (JsonValue element : array.elements()) {
                    children.add(new Node(element));
                }
            }
            return children.iterator();
        }
    }

    private static void assertEquals(Object expected, Object actual) {
        expect(actual).toBe(expected);
    }

    private static Path repositoryRoot() {
        Path current = Path.of("").toAbsolutePath();
        while (current != null) {
            if (Files.isDirectory(current.resolve("code/specs/fixtures/build-tool-v1"))) {
                return current;
            }
            current = current.getParent();
        }
        throw new IllegalStateException("repository root not found");
    }
}
