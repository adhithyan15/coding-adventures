package com.codingadventures.boardvmprotocol;

import java.io.IOException;
import java.io.StringWriter;
import java.lang.reflect.InvocationTargetException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.UUID;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

/** Paired source-copy control proving aggregate budgets precede UTF-8 materialization. */
final class PreflightOrderingControl {
    private static final String PACKAGE_PATH = "com/codingadventures/boardvmprotocol/";
    private static final String SUBJECT_SOURCE_PATH = PACKAGE_PATH + "PayloadCodec.java";
    private static final String OBSERVER_CLASS = "CopyObserver";
    private static final String RUNNER_CLASS = "PreflightControlRunner";
    private static final String BASELINE_RESULT = "hello=ok/8/1,limit_exceeded/0;"
            + "ack=ok/15/2,limit_exceeded/0;caps=ok/12/2,limit_exceeded/0";
    private static final String MUTANT_RESULT = "hello=ok/8/1,limit_exceeded/1;"
            + "ack=ok/15/2,limit_exceeded/2;caps=ok/12/2,limit_exceeded/2";
    private static final String UTF8_MATERIALIZER = "            ByteBuffer encoded = StandardCharsets.UTF_8.newEncoder()";
    private static final String PREFLIGHT_METHOD = "    private static void requirePayloadBudget(long encodedSize, Limits limits) {\n"
            + "        if (encodedSize > limits.maxPayloadBytes()) {\n"
            + "            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, encodedSize);\n"
            + "        }\n"
            + "    }";
    private static final String OBSERVER_SOURCE = """
            package com.codingadventures.boardvmprotocol;

            final class CopyObserver {
                private static boolean armed;
                private static long materializedBytes;

                private CopyObserver() {}

                static void reset() {
                    armed = false;
                    materializedBytes = 0;
                }

                static void arm() {
                    armed = true;
                }

                static void disarm() {
                    armed = false;
                }

                static void record(int size) {
                    if (armed) {
                        materializedBytes += size;
                    }
                }

                static long materializedBytes() {
                    return materializedBytes;
                }
            }
            """;
    private static final String RUNNER_SOURCE = """
            package com.codingadventures.boardvmprotocol;

            public final class PreflightControlRunner {
                private PreflightControlRunner() {}

                public static String run() {
                    Limits helloExact = new Limits(8, 1, 0);
                    Limits helloOver = new Limits(7, 1, 0);
                    String hello = capture(() -> "ok/" + PayloadCodec.encodeHello(
                            new Payloads.Hello(1, 1, "x", 0), helloExact).length);
                    String helloFailure = capture(() -> "ok/" + PayloadCodec.encodeHello(
                            new Payloads.Hello(1, 1, "x", 0), helloOver).length);

                    Limits ackExact = new Limits(15, 1, 0);
                    Limits ackOver = new Limits(14, 1, 0);
                    String ack = capture(() -> "ok/" + PayloadCodec.encodeHelloAck(
                            new Payloads.HelloAck(1, "a", "b", 0, 0, 0), ackExact).length);
                    String ackFailure = capture(() -> "ok/" + PayloadCodec.encodeHelloAck(
                            new Payloads.HelloAck(1, "a", "b", 0, 0, 0), ackOver).length);

                    Limits capsExact = new Limits(12, 1, 0);
                    Limits capsOver = new Limits(11, 1, 0);
                    String caps = capture(() -> "ok/" + PayloadCodec.encodeCapsReportHeader(
                            new Payloads.CapsReportHeader("a", "b", 0, 0, 0, false, 0, 0), capsExact).length);
                    String capsFailure = capture(() -> "ok/" + PayloadCodec.encodeCapsReportHeader(
                            new Payloads.CapsReportHeader("a", "b", 0, 0, 0, false, 0, 0), capsOver).length);

                    return "hello=" + hello + "," + helloFailure + ";ack=" + ack + "," + ackFailure
                            + ";caps=" + caps + "," + capsFailure;
                }

                private static String capture(java.util.function.Supplier<String> operation) {
                    CopyObserver.reset();
                    CopyObserver.arm();
                    String outcome;
                    try {
                        outcome = operation.get();
                    } catch (ProtocolException error) {
                        outcome = error.category();
                    } finally {
                        CopyObserver.disarm();
                    }
                    return outcome + "/" + CopyObserver.materializedBytes();
                }
            }
            """;

    private PreflightOrderingControl() {}

    static void run() {
        Path packageRoot = Path.of("").toAbsolutePath().normalize();
        Path sourceRoot = packageRoot.resolve("src/main/java");
        Path testRoot = packageRoot.resolve("src/test/java");
        Path receipts = packageRoot.resolve("gradle-build/preflight-controls");
        Path runRoot;
        try {
            Files.createDirectories(receipts);
            runRoot = Files.createDirectory(receipts.resolve("run-" + UUID.randomUUID()));
            runPair(sourceRoot, testRoot, runRoot);
        } catch (IOException error) {
            throw new AssertionError("preflight source-copy control could not retain its artifacts", error);
        }
    }

    private static void runPair(Path sourceRoot, Path testRoot, Path runRoot) throws IOException {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        if (compiler == null) {
            throw new AssertionError("JDK compiler is required for the paired source control");
        }
        List<Path> productionSources = javaFiles(sourceRoot);
        if (productionSources.isEmpty()) {
            throw new AssertionError("production source inventory is empty");
        }
        Map<String, String> originalSources = sourceHashes(sourceRoot, productionSources);
        Path testSource = testRoot.resolve(PACKAGE_PATH + "PreflightOrderingControl.java");
        Path protocolTestSource = testRoot.resolve(PACKAGE_PATH + "ProtocolTest.java");
        Map<String, String> testHashes = new TreeMap<>();
        testHashes.put("PreflightOrderingControl.java", hash(Files.readAllBytes(testSource)));
        testHashes.put("ProtocolTest.java", hash(Files.readAllBytes(protocolTestSource)));

        Path baselineSource = runRoot.resolve("baseline/src");
        Path mutantSource = runRoot.resolve("mutant/src");
        Path baselineClasses = runRoot.resolve("baseline/classes");
        Path mutantClasses = runRoot.resolve("mutant/classes");
        Files.createDirectories(baselineClasses);
        Files.createDirectories(mutantClasses);
        Map<String, String> baselineSources = materializeSources(productionSources, sourceRoot,
                baselineSource, false);
        Map<String, String> mutantSources = materializeSources(productionSources, sourceRoot,
                mutantSource, true);
        requireOnlySubjectMutation(baselineSources, mutantSources);

        String observerPath = PACKAGE_PATH + OBSERVER_CLASS + ".java";
        String runnerPath = PACKAGE_PATH + RUNNER_CLASS + ".java";
        writeSource(baselineSource, observerPath, OBSERVER_SOURCE);
        writeSource(mutantSource, observerPath, OBSERVER_SOURCE);
        writeSource(baselineSource, runnerPath, RUNNER_SOURCE);
        writeSource(mutantSource, runnerPath, RUNNER_SOURCE);

        String baselineCompile = compile(compiler, baselineSource, baselineClasses);
        String mutantCompile = compile(compiler, mutantSource, mutantClasses);
        Map<String, String> baselineClassHashes = treeHashes(baselineClasses);
        Map<String, String> mutantClassHashes = treeHashes(mutantClasses);
        Map<String, String> actualRunnerHashes = actualRunnerHashes();
        String observerDiff = "ByteWriter.java: insert CopyObserver.record(size) immediately before UTF-8 ByteBuffer materialization";
        String mutation = "PayloadCodec.requirePayloadBudget body replaced with no-op; all other projected sources identical";
        String subjectBefore = baselineSources.get(SUBJECT_SOURCE_PATH);
        String subjectAfter = mutantSources.get(SUBJECT_SOURCE_PATH);
        if (subjectBefore == null || subjectAfter == null || subjectBefore.equals(subjectAfter)) {
            throw new AssertionError("paired source control did not produce its one intended subject delta");
        }
        String mutationDiffHash = hash((SUBJECT_SOURCE_PATH + "\nBASELINE=" + subjectBefore
                + "\nMUTANT=" + subjectAfter + "\n").getBytes(StandardCharsets.UTF_8));

        String preexecution = manifest("PREEXECUTION", originalSources, baselineSources, mutantSources,
                baselineClassHashes, mutantClassHashes, testHashes, actualRunnerHashes,
                observerDiff, mutation, subjectBefore, subjectAfter, mutationDiffHash, compiler);
        Files.writeString(runRoot.resolve("preexecution.txt"), preexecution, StandardCharsets.UTF_8);
        Files.writeString(runRoot.resolve("baseline-compile.txt"), baselineCompile, StandardCharsets.UTF_8);
        Files.writeString(runRoot.resolve("mutant-compile.txt"), mutantCompile, StandardCharsets.UTF_8);
        if (!baselineCompile.startsWith("SUCCESS\n") || !mutantCompile.startsWith("SUCCESS\n")) {
            throw new AssertionError("paired source-copy control did not compile");
        }

        String baselineResult = invokeRunner(baselineClasses);
        String mutantResult = invokeRunner(mutantClasses);
        Files.writeString(runRoot.resolve("baseline.raw"), baselineResult + "\n", StandardCharsets.UTF_8);
        Files.writeString(runRoot.resolve("mutant.raw"), mutantResult + "\n", StandardCharsets.UTF_8);
        boolean baselinePass = BASELINE_RESULT.equals(baselineResult);
        boolean mutantDetected = MUTANT_RESULT.equals(mutantResult);
        boolean binariesUnchanged = baselineClassHashes.equals(treeHashes(baselineClasses))
                && mutantClassHashes.equals(treeHashes(mutantClasses));
        String result = "baseline_expected=" + baselinePass + "\n"
                + "mutant_expected_counterexamples=" + mutantDetected + "\n"
                + "named_counterexample=aggregate-budget preflight was removed; payload-sized UTF-8 materialization count became positive\n"
                + "control_classfiles_unchanged=" + binariesUnchanged + "\n"
                + "baseline=" + baselineResult + "\nmutant=" + mutantResult + "\n";
        Files.writeString(runRoot.resolve("result.txt"), result, StandardCharsets.UTF_8);
        if (!baselinePass || !mutantDetected || !binariesUnchanged) {
            throw new AssertionError("preflight ordering control failed; retained result at "
                    + runRoot.resolve("result.txt"));
        }
    }

    private static Map<String, String> materializeSources(List<Path> files, Path sourceRoot,
            Path destination, boolean mutate) throws IOException {
        Map<String, String> projected = new TreeMap<>();
        for (Path file : files) {
            String relative = sourceRoot.relativize(file).toString().replace('\\', '/');
            String source = Files.readString(file, StandardCharsets.UTF_8);
            if (relative.endsWith("/ByteWriter.java")) {
                int at = source.indexOf(UTF8_MATERIALIZER);
                if (at < 0 || at != source.lastIndexOf(UTF8_MATERIALIZER)) {
                    throw new AssertionError("UTF-8 materializer anchor is absent or ambiguous");
                }
                source = source.replace(UTF8_MATERIALIZER,
                        "            CopyObserver.record(size);\n" + UTF8_MATERIALIZER);
            }
            if (mutate && relative.endsWith("/PayloadCodec.java")) {
                if (source.indexOf(PREFLIGHT_METHOD) < 0 || source.indexOf(PREFLIGHT_METHOD)
                        != source.lastIndexOf(PREFLIGHT_METHOD)) {
                    throw new AssertionError("aggregate preflight subject is absent or ambiguous");
                }
                source = source.replace(PREFLIGHT_METHOD,
                        "    private static void requirePayloadBudget(long encodedSize, Limits limits) {\n"
                                + "        // Subject mutant: omit aggregate size preflight.\n"
                                + "    }");
            }
            writeSource(destination, relative, source);
            projected.put(relative, hash(source.getBytes(StandardCharsets.UTF_8)));
        }
        return projected;
    }

    private static void requireOnlySubjectMutation(Map<String, String> baseline, Map<String, String> mutant) {
        if (!baseline.keySet().equals(mutant.keySet())) {
            throw new AssertionError("baseline and mutant source membership differ");
        }
        List<String> changed = new ArrayList<>();
        for (String path : baseline.keySet()) {
            if (!baseline.get(path).equals(mutant.get(path))) {
                changed.add(path);
            }
        }
        if (!changed.equals(List.of("com/codingadventures/boardvmprotocol/PayloadCodec.java"))) {
            throw new AssertionError("unexpected source-copy mutant delta: " + changed);
        }
    }

    private static String compile(JavaCompiler compiler, Path sourceRoot, Path classRoot) throws IOException {
        List<Path> sources = javaFiles(sourceRoot);
        DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
        StringWriter messages = new StringWriter();
        try (StandardJavaFileManager manager = compiler.getStandardFileManager(diagnostics, null,
                StandardCharsets.UTF_8)) {
            Iterable<? extends JavaFileObject> units = manager.getJavaFileObjectsFromPaths(sources);
            boolean success = Boolean.TRUE.equals(compiler.getTask(messages, manager, diagnostics,
                    List.of("--release", "21", "-proc:none", "-d", classRoot.toString()), null, units).call());
            if (success) {
                return "SUCCESS\n" + messages;
            }
            StringBuilder output = new StringBuilder(messages.toString());
            diagnostics.getDiagnostics().forEach(diagnostic -> output.append(diagnostic).append('\n'));
            return output.toString();
        }
    }

    private static String invokeRunner(Path classes) {
        try (URLClassLoader loader = new URLClassLoader(new URL[]{classes.toUri().toURL()}, null)) {
            Class<?> runner = Class.forName("com.codingadventures.boardvmprotocol." + RUNNER_CLASS, true, loader);
            return (String) runner.getDeclaredMethod("run").invoke(null);
        } catch (IOException | ReflectiveOperationException error) {
            throw new AssertionError("could not run an isolated preflight source copy", error);
        }
    }

    private static String manifest(String label, Map<String, String> originalSources,
            Map<String, String> baselineSources, Map<String, String> mutantSources,
            Map<String, String> baselineClasses, Map<String, String> mutantClasses,
            Map<String, String> testHashes, Map<String, String> actualRunnerHashes,
            String observerDiff, String mutation, String subjectBefore, String subjectAfter,
            String mutationDiffHash, JavaCompiler compiler) {
        StringBuilder text = new StringBuilder(label).append('\n');
        text.append("java_version=").append(System.getProperty("java.version")).append('\n');
        text.append("java_home=").append(System.getProperty("java.home")).append('\n');
        text.append("compiler_class=").append(compiler.getClass().getName()).append('\n');
        text.append("observer_diff=").append(observerDiff).append('\n');
        text.append("observer_source_sha256=").append(hash(OBSERVER_SOURCE.getBytes(StandardCharsets.UTF_8)))
                .append('\n');
        text.append("control_runner_source_sha256=").append(hash(RUNNER_SOURCE.getBytes(StandardCharsets.UTF_8)))
                .append('\n');
        text.append("subject_mutation=").append(mutation).append('\n');
        text.append("subject_before_sha256=").append(subjectBefore).append('\n');
        text.append("subject_after_sha256=").append(subjectAfter).append('\n');
        text.append("subject_mutation_diff_sha256=").append(mutationDiffHash).append('\n');
        appendHashes(text, "original_source", originalSources);
        appendHashes(text, "baseline_instrumented_source", baselineSources);
        appendHashes(text, "mutant_instrumented_source", mutantSources);
        appendHashes(text, "baseline_preexecution_class", baselineClasses);
        appendHashes(text, "mutant_preexecution_class", mutantClasses);
        appendHashes(text, "test_source", testHashes);
        appendHashes(text, "actual_runner_class", actualRunnerHashes);
        return text.toString();
    }

    private static void appendHashes(StringBuilder text, String prefix, Map<String, String> hashes) {
        hashes.forEach((path, digest) -> text.append(prefix).append('.').append(path).append('=')
                .append(digest).append('\n'));
    }

    private static Map<String, String> actualRunnerHashes() {
        Map<String, String> hashes = new TreeMap<>();
        hashClass(ProtocolTest.class, "ProtocolTest.class", hashes);
        hashClass(PreflightOrderingControl.class, "PreflightOrderingControl.class", hashes);
        return hashes;
    }

    private static void hashClass(Class<?> type, String name, Map<String, String> destination) {
        try (var input = type.getResourceAsStream(type.getSimpleName() + ".class")) {
            if (input == null) {
                throw new AssertionError("actual test runner class resource is missing: " + name);
            }
            destination.put(name, hash(input.readAllBytes()));
        } catch (IOException error) {
            throw new AssertionError("could not hash actual test runner class: " + name, error);
        }
    }

    private static List<Path> javaFiles(Path root) throws IOException {
        try (var paths = Files.walk(root)) {
            return paths.filter(path -> Files.isRegularFile(path) && path.toString().endsWith(".java"))
                    .sorted(Comparator.comparing(path -> path.toString()))
                    .toList();
        }
    }

    private static Map<String, String> sourceHashes(Path root, List<Path> files) throws IOException {
        Map<String, String> hashes = new TreeMap<>();
        for (Path file : files) {
            if (!Files.isRegularFile(file, java.nio.file.LinkOption.NOFOLLOW_LINKS)) {
                throw new AssertionError("source-copy input is not a regular file: " + file);
            }
            hashes.put(root.relativize(file).toString().replace('\\', '/'), hash(Files.readAllBytes(file)));
        }
        return hashes;
    }

    private static Map<String, String> treeHashes(Path root) throws IOException {
        Map<String, String> hashes = new TreeMap<>();
        try (var paths = Files.walk(root)) {
            for (Path file : paths.filter(path -> Files.isRegularFile(path)
                    && path.toString().endsWith(".class")).sorted().toList()) {
                hashes.put(root.relativize(file).toString().replace('\\', '/'), hash(Files.readAllBytes(file)));
            }
        }
        return hashes;
    }

    private static void writeSource(Path root, String relative, String source) throws IOException {
        Path target = root.resolve(relative);
        Files.createDirectories(target.getParent());
        Files.writeString(target, source, StandardCharsets.UTF_8);
    }

    private static String hash(byte[] bytes) {
        try {
            return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
        } catch (NoSuchAlgorithmException error) {
            throw new AssertionError("JDK SHA-256 is unavailable", error);
        }
    }
}
