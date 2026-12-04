package com.codingadventures.boardvmprotocol;

import java.io.IOException;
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

/** Isolated one-change production mutants checked by named public API assertions. */
final class SemanticMutationControl {
    private static final String PACKAGE_PATH = "com/codingadventures/boardvmprotocol/";
    private static final String RUNNER_PATH = PACKAGE_PATH + "SemanticMutationRunner.java";
    private static final String OBSERVER_PATH = PACKAGE_PATH + "CopyObserver.java";
    private static final String OBSERVER_SOURCE = """
            package com.codingadventures.boardvmprotocol;

            final class CopyObserver {
                private static boolean armed;
                private static int bytes;
                private CopyObserver() {}
                static void reset() { armed = false; bytes = 0; }
                static void arm() { armed = true; }
                static void disarm() { armed = false; }
                static void record(int count) { if (armed) bytes += count; }
                static int bytes() { return bytes; }
            }
            """;
    private static final String RUNNER_SOURCE = """
            package com.codingadventures.boardvmprotocol;

            import java.nio.charset.StandardCharsets;
            import java.util.Arrays;

            public final class SemanticMutationRunner {
                private SemanticMutationRunner() {}

                public static void main(String[] args) {
                    if (args.length != 1) throw new AssertionError("one control name is required");
                    String control = args[0];
                    switch (control) {
                        case "crc-polynomial" -> crcPolynomial();
                        case "crc-verification" -> crcVerification();
                        case "cobs-zero-guard" -> cobsZeroGuard();
                        case "malformed-utf8" -> malformedUtf8();
                        case "payload-consumption" -> exactPayloadConsumption();
                        case "frame-array-alias" -> frameArrayOwnership();
                        case "input-size-before-cobs-allocation" -> inputSizeBeforeAllocation();
                        default -> throw new AssertionError("unknown control " + control);
                    }
                    System.out.print("CONTROL_PASS:" + control + "\\n");
                }

                private static void crcPolynomial() {
                    byte[] input = "123456789".getBytes(StandardCharsets.US_ASCII);
                    require(Crc16.compute(input) == 0x29B1, "crc-polynomial: independent published check vector");
                }

                private static void crcVerification() {
                    Limits limits = Limits.defaults();
                    byte[] raw = FrameCodec.encodeRawFrame(new Frame(1, 0, 0x80, 7, new byte[0], limits), limits);
                    raw[raw.length - 1] ^= 1;
                    String category = category(() -> FrameCodec.decodeRawFrame(raw, 0, raw.length, limits));
                    require("bad_crc".equals(category), "crc-verification: corrupted raw frame must be rejected");
                }

                private static void cobsZeroGuard() {
                    String category = category(() -> Cobs.decode(new byte[]{0}, 0, 1, Limits.defaults()));
                    require("invalid_cobs".equals(category), "cobs-zero-guard: zero code byte must be rejected");
                }

                private static void malformedUtf8() {
                    byte[] encodedString = new byte[]{8, 1, (byte) 0xFF};
                    String category = category(() -> PayloadCodec.decodeValue(encodedString, Limits.defaults()));
                    require("invalid_utf8".equals(category), "malformed-utf8: malformed input must be rejected");
                }

                private static void exactPayloadConsumption() {
                    String category = category(() -> PayloadCodec.decodeValue(new byte[]{0, 99}, Limits.defaults()));
                    require("trailing_bytes".equals(category), "payload-consumption: trailing byte must be rejected");
                }

                private static void frameArrayOwnership() {
                    Limits limits = Limits.defaults();
                    byte[] source = new byte[]{1, 2, 3};
                    Frame frame = new Frame(1, 0, 0x80, 7, source, limits);
                    source[0] = 9;
                    require(Arrays.equals(frame.payload(), new byte[]{1, 2, 3}),
                            "frame-array-alias: constructor must detach caller payload");
                    byte[] exposed = frame.payload();
                    exposed[1] = 9;
                    require(Arrays.equals(frame.payload(), new byte[]{1, 2, 3}),
                            "frame-array-alias: accessor must return a detached payload");
                }

                private static void inputSizeBeforeAllocation() {
                    Limits limits = new Limits(0, 0, 0);
                    byte[] oversized = new byte[limits.maxWireFrameBytes() + 1];
                    CopyObserver.reset();
                    CopyObserver.arm();
                    String category;
                    try {
                        category = category(() -> Cobs.decode(oversized, 0, oversized.length, limits));
                    } finally {
                        CopyObserver.disarm();
                    }
                    require("limit_exceeded".equals(category) && CopyObserver.bytes() == 0,
                            "input-size-before-cobs-allocation: expected limit_exceeded with zero allocated output bytes; got "
                                    + category + " and " + CopyObserver.bytes());
                }

                private static String category(Runnable action) {
                    try {
                        action.run();
                        return "accepted";
                    } catch (ProtocolException error) {
                        return error.category();
                    }
                }

                private static void require(boolean condition, String message) {
                    if (!condition) throw new AssertionError("SEMANTIC_CONTROL:" + message);
                }
            }
            """;

    private record Mutation(String name, String sourcePath, String anchor, String replacement,
            boolean allocationObserver) {}

    private static final List<Mutation> MUTATIONS = List.of(
            new Mutation("crc-polynomial", PACKAGE_PATH + "Crc16.java", "^ 0x1021", "^ 0x1023", false),
            new Mutation("crc-verification", PACKAGE_PATH + "FrameCodec.java", "if (actualCrc != expectedCrc)",
                    "if (false)", false),
            new Mutation("cobs-zero-guard", PACKAGE_PATH + "Cobs.java", "if (code == 0)", "if (false)", false),
            new Mutation("malformed-utf8", PACKAGE_PATH + "ByteReader.java",
                    "onMalformedInput(CodingErrorAction.REPORT)", "onMalformedInput(CodingErrorAction.REPLACE)", false),
            new Mutation("payload-consumption", PACKAGE_PATH + "PayloadCodec.java",
                    "Payloads.Value value = readValue(in);\n        in.requireEnd();\n        return value;",
                    "Payloads.Value value = readValue(in);\n        return value;", false),
            new Mutation("frame-array-alias", PACKAGE_PATH + "Frame.java",
                    "this.payload = new byte[payload.length];\n        System.arraycopy(payload, 0, this.payload, 0, payload.length);",
                    "this.payload = payload;", false),
            new Mutation("input-size-before-cobs-allocation", PACKAGE_PATH + "Cobs.java",
                    "if (length > limits.maxWireFrameBytes())", "if (false)", true));

    private SemanticMutationControl() {}

    static void run() {
        Path packageRoot = Path.of("").toAbsolutePath().normalize();
        Path productionRoot = packageRoot.resolve("src/main/java");
        Path testRoot = packageRoot.resolve("src/test/java");
        Path receiptRoot = packageRoot.resolve("gradle-build/semantic-controls");
        try {
            Files.createDirectories(receiptRoot);
            JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
            if (compiler == null) throw new AssertionError("JDK compiler is required for semantic controls");
            List<Path> production = javaFiles(productionRoot);
            if (production.isEmpty()) throw new AssertionError("production source inventory is empty");
            Map<String, String> original = sourceHashes(productionRoot, production);
            byte[] controlSource = Files.readAllBytes(testRoot.resolve(PACKAGE_PATH + "SemanticMutationControl.java"));
            byte[] protocolTestSource = Files.readAllBytes(testRoot.resolve(PACKAGE_PATH + "ProtocolTest.java"));
            String runnerHash = hash(RUNNER_SOURCE.getBytes(StandardCharsets.UTF_8));
            String observerHash = hash(OBSERVER_SOURCE.getBytes(StandardCharsets.UTF_8));
            String controlClassHash = classHash(SemanticMutationControl.class);
            String protocolTestClassHash = classHash(ProtocolTest.class);
            String javaExecutable = javaExecutable();
            String javaHash = hash(Files.readAllBytes(Path.of(javaExecutable)));
            for (Mutation mutation : MUTATIONS) {
                runMutation(compiler, productionRoot, production, original, receiptRoot, mutation,
                        controlSource, protocolTestSource, runnerHash, observerHash, controlClassHash,
                        protocolTestClassHash, javaExecutable, javaHash);
            }
        } catch (IOException error) {
            throw new AssertionError("semantic source-copy controls could not retain evidence", error);
        }
    }

    private static void runMutation(JavaCompiler compiler, Path productionRoot, List<Path> production,
            Map<String, String> original, Path receiptRoot, Mutation mutation, byte[] controlSource,
            byte[] protocolTestSource, String runnerHash, String observerHash, String controlClassHash,
            String protocolTestClassHash, String javaExecutable, String javaHash) throws IOException {
        Path runRoot = Files.createDirectory(receiptRoot.resolve(mutation.name() + "-" + UUID.randomUUID()));
        Path baselineSource = runRoot.resolve("baseline/src");
        Path mutantSource = runRoot.resolve("mutant/src");
        Path baselineClasses = runRoot.resolve("baseline/classes");
        Path mutantClasses = runRoot.resolve("mutant/classes");
        Files.createDirectories(baselineClasses);
        Files.createDirectories(mutantClasses);
        Map<String, String> baselineSources = materialize(production, productionRoot, baselineSource, null);
        Map<String, String> mutantSources = materialize(production, productionRoot, mutantSource, mutation);
        writeSource(baselineSource, RUNNER_PATH, RUNNER_SOURCE);
        writeSource(mutantSource, RUNNER_PATH, RUNNER_SOURCE);
        baselineSources.put(RUNNER_PATH, runnerHash);
        mutantSources.put(RUNNER_PATH, runnerHash);
        writeSource(baselineSource, OBSERVER_PATH, OBSERVER_SOURCE);
        writeSource(mutantSource, OBSERVER_PATH, OBSERVER_SOURCE);
        baselineSources.put(OBSERVER_PATH, observerHash);
        mutantSources.put(OBSERVER_PATH, observerHash);
        Path testInputs = runRoot.resolve("test-inputs");
        writeSource(testInputs, PACKAGE_PATH + "SemanticMutationControl.java",
                new String(controlSource, StandardCharsets.UTF_8));
        writeSource(testInputs, PACKAGE_PATH + "ProtocolTest.java",
                new String(protocolTestSource, StandardCharsets.UTF_8));
        writeSource(testInputs, RUNNER_PATH, RUNNER_SOURCE);
        if (mutation.allocationObserver()) {
            baselineSources = instrumentCobsAllocation(baselineSources, baselineSource);
            mutantSources = instrumentCobsAllocation(mutantSources, mutantSource);
        }
        requireSingleMutation(baselineSources, mutantSources, mutation.sourcePath());
        String baselineCompile = compile(compiler, baselineSource, baselineClasses);
        String mutantCompile = compile(compiler, mutantSource, mutantClasses);
        Files.writeString(runRoot.resolve("baseline-compile.txt"), baselineCompile, StandardCharsets.UTF_8);
        Files.writeString(runRoot.resolve("mutant-compile.txt"), mutantCompile, StandardCharsets.UTF_8);
        if (!baselineCompile.startsWith("SUCCESS\n") || !mutantCompile.startsWith("SUCCESS\n")) {
            Files.writeString(runRoot.resolve("preexecution.txt"), "compile_failure=true\n", StandardCharsets.UTF_8);
            throw new AssertionError("semantic mutant " + mutation.name() + " did not compile; retained at " + runRoot);
        }
        Map<String, String> baselineClassesBefore = treeHashes(baselineClasses);
        Map<String, String> mutantClassesBefore = treeHashes(mutantClasses);
        StringBuilder manifest = new StringBuilder("PREEXECUTION\n");
        manifest.append("mutation=").append(mutation.name()).append('\n');
        manifest.append("mutation_source_path=").append(mutation.sourcePath()).append('\n');
        manifest.append("mutation_anchor_sha256=").append(hash(mutation.anchor().getBytes(StandardCharsets.UTF_8))).append('\n');
        manifest.append("mutation_replacement_sha256=").append(hash(mutation.replacement().getBytes(StandardCharsets.UTF_8))).append('\n');
        manifest.append("runner_source_sha256=").append(runnerHash).append('\n');
        manifest.append("semantic_control_source_sha256=").append(hash(controlSource)).append('\n');
        manifest.append("protocol_test_source_sha256=").append(hash(protocolTestSource)).append('\n');
        manifest.append("semantic_control_class_sha256=").append(controlClassHash).append('\n');
        manifest.append("protocol_test_class_sha256=").append(protocolTestClassHash).append('\n');
        manifest.append("java_executable=").append(javaExecutable).append('\n');
        manifest.append("java_executable_sha256=").append(javaHash).append('\n');
        manifest.append("java_version=").append(System.getProperty("java.version")).append('\n');
        manifest.append("compiler_class=").append(compiler.getClass().getName()).append('\n');
        appendHashes(manifest, "original_source", original);
        appendHashes(manifest, "baseline_source", baselineSources);
        appendHashes(manifest, "mutant_source", mutantSources);
        appendHashes(manifest, "baseline_preexecution_class", baselineClassesBefore);
        appendHashes(manifest, "mutant_preexecution_class", mutantClassesBefore);
        manifest.append("baseline_argv=").append(javaExecutable).append(" -cp ").append(baselineClasses)
                .append(" com.codingadventures.boardvmprotocol.SemanticMutationRunner ").append(mutation.name()).append('\n');
        manifest.append("mutant_argv=").append(javaExecutable).append(" -cp ").append(mutantClasses)
                .append(" com.codingadventures.boardvmprotocol.SemanticMutationRunner ").append(mutation.name()).append('\n');
        manifest.append("child_cwd=").append(baselineClasses).append(" (mutant uses its own classes directory)\n");
        Map<String, String> childEnvironment = controlledEnvironment();
        StringBuilder environmentFrame = new StringBuilder();
        childEnvironment.forEach((key, value) -> environmentFrame.append(key).append('=').append(value).append('\n'));
        manifest.append("child_environment_keys=").append(childEnvironment.keySet()).append('\n');
        manifest.append("child_environment_sha256=").append(hash(environmentFrame.toString()
                .getBytes(StandardCharsets.UTF_8))).append('\n');
        Files.writeString(runRoot.resolve("preexecution.txt"), manifest, StandardCharsets.UTF_8);

        ProcessResult baseline = execute(javaExecutable, baselineClasses, mutation.name(), childEnvironment);
        ProcessResult mutant = execute(javaExecutable, mutantClasses, mutation.name(), childEnvironment);
        writeResult(runRoot.resolve("baseline"), baseline);
        writeResult(runRoot.resolve("mutant"), mutant);
        boolean baselinePass = baseline.status() == 0
                && baseline.stdout().equals("CONTROL_PASS:" + mutation.name() + "\n") && baseline.stderr().isEmpty();
        boolean mutantDetected = mutant.status() == 1
                && mutant.stderr().contains("SEMANTIC_CONTROL:" + mutation.name() + ":");
        boolean classesUnchanged = baselineClassesBefore.equals(treeHashes(baselineClasses))
                && mutantClassesBefore.equals(treeHashes(mutantClasses));
        String result = "baseline_named_assertion_pass=" + baselinePass + "\n"
                + "mutant_named_assertion_detected=" + mutantDetected + "\n"
                + "classfiles_unchanged_after_execution=" + classesUnchanged + "\n"
                + "baseline_status=" + baseline.status() + "\n"
                + "baseline_stdout=" + baseline.stdout().replace("\n", "\\n") + "\n"
                + "baseline_stderr=" + baseline.stderr().replace("\n", "\\n") + "\n"
                + "mutant_status=" + mutant.status() + "\n"
                + "mutant_stdout=" + mutant.stdout().replace("\n", "\\n") + "\n"
                + "mutant_stderr=" + mutant.stderr().replace("\n", "\\n") + "\n";
        Files.writeString(runRoot.resolve("result.txt"), result, StandardCharsets.UTF_8);
        if (!baselinePass || !mutantDetected || !classesUnchanged) {
            throw new AssertionError("semantic control failed for " + mutation.name() + "; retained at " + runRoot);
        }
    }

    private record ProcessResult(String stdout, String stderr, int status) {}

    private static ProcessResult execute(String javaExecutable, Path classes, String mutation,
            Map<String, String> childEnvironment) {
        try {
            ProcessBuilder builder = new ProcessBuilder(javaExecutable, "-cp", classes.toString(),
                    "com.codingadventures.boardvmprotocol.SemanticMutationRunner", mutation);
            builder.directory(classes.toFile());
            Map<String, String> environment = builder.environment();
            environment.clear();
            environment.putAll(childEnvironment);
            Process process = builder.start();
            byte[] stdout = process.getInputStream().readAllBytes();
            byte[] stderr = process.getErrorStream().readAllBytes();
            return new ProcessResult(new String(stdout, StandardCharsets.UTF_8),
                    new String(stderr, StandardCharsets.UTF_8), process.waitFor());
        } catch (IOException error) {
            throw new AssertionError("could not execute isolated semantic control " + mutation, error);
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new AssertionError("interrupted isolated semantic control " + mutation, error);
        }
    }

    private static void writeResult(Path directory, ProcessResult result) throws IOException {
        Files.writeString(directory.resolve("process.stdout"), result.stdout(), StandardCharsets.UTF_8);
        Files.writeString(directory.resolve("process.stderr"), result.stderr(), StandardCharsets.UTF_8);
        Files.writeString(directory.resolve("exit-status.txt"), Integer.toString(result.status()) + "\n",
                StandardCharsets.UTF_8);
    }

    private static Map<String, String> materialize(List<Path> files, Path sourceRoot, Path destination,
            Mutation mutation) throws IOException {
        Map<String, String> hashes = new TreeMap<>();
        for (Path file : files) {
            String relative = sourceRoot.relativize(file).toString().replace('\\', '/');
            String source = Files.readString(file, StandardCharsets.UTF_8);
            if (mutation != null && relative.equals(mutation.sourcePath())) {
                if (source.indexOf(mutation.anchor()) < 0 || source.indexOf(mutation.anchor())
                        != source.lastIndexOf(mutation.anchor())) {
                    throw new AssertionError("mutation anchor is absent or ambiguous: " + mutation.name());
                }
                source = source.replace(mutation.anchor(), mutation.replacement());
            }
            writeSource(destination, relative, source);
            hashes.put(relative, hash(source.getBytes(StandardCharsets.UTF_8)));
        }
        return hashes;
    }

    private static Map<String, String> instrumentCobsAllocation(Map<String, String> hashes, Path sourceRoot)
            throws IOException {
        String path = PACKAGE_PATH + "Cobs.java";
        String anchor = "        byte[] output = new byte[Math.min(length, limits.maxRawFrameBytes())];";
        Path file = sourceRoot.resolve(path);
        String source = Files.readString(file, StandardCharsets.UTF_8);
        if (source.indexOf(anchor) < 0 || source.indexOf(anchor) != source.lastIndexOf(anchor)) {
            throw new AssertionError("COBS allocation observer anchor is absent or ambiguous");
        }
        source = source.replace(anchor, "        CopyObserver.record(Math.min(length, limits.maxRawFrameBytes()));\n" + anchor);
        writeSource(sourceRoot, path, source);
        hashes.put(path, hash(source.getBytes(StandardCharsets.UTF_8)));
        return hashes;
    }

    private static void requireSingleMutation(Map<String, String> baseline, Map<String, String> mutant,
            String expectedPath) {
        if (!baseline.keySet().equals(mutant.keySet())) throw new AssertionError("source-copy membership differs");
        List<String> changed = new ArrayList<>();
        for (String path : baseline.keySet()) {
            if (!baseline.get(path).equals(mutant.get(path))) changed.add(path);
        }
        if (!changed.equals(List.of(expectedPath))) {
            throw new AssertionError("expected one changed production path " + expectedPath + ", saw " + changed);
        }
    }

    private static String compile(JavaCompiler compiler, Path sourceRoot, Path classRoot) throws IOException {
        List<Path> sources = javaFiles(sourceRoot);
        DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
        StringBuilder output = new StringBuilder();
        try (StandardJavaFileManager manager = compiler.getStandardFileManager(diagnostics, null,
                StandardCharsets.UTF_8)) {
            Iterable<? extends JavaFileObject> units = manager.getJavaFileObjectsFromPaths(sources);
            boolean success = Boolean.TRUE.equals(compiler.getTask(null, manager, diagnostics,
                    List.of("--release", "21", "-proc:none", "-d", classRoot.toString()), null, units).call());
            diagnostics.getDiagnostics().forEach(diagnostic -> output.append(diagnostic).append('\n'));
            return (success ? "SUCCESS\n" : "FAILURE\n") + output;
        }
    }

    private static List<Path> javaFiles(Path root) throws IOException {
        try (var paths = Files.walk(root)) {
            return paths.filter(path -> Files.isRegularFile(path) && path.toString().endsWith(".java"))
                    .sorted(Comparator.comparing(path -> path.toString())).toList();
        }
    }

    private static Map<String, String> sourceHashes(Path root, List<Path> files) throws IOException {
        Map<String, String> hashes = new TreeMap<>();
        for (Path file : files) hashes.put(root.relativize(file).toString().replace('\\', '/'),
                hash(Files.readAllBytes(file)));
        return hashes;
    }

    private static Map<String, String> treeHashes(Path root) throws IOException {
        Map<String, String> hashes = new TreeMap<>();
        for (Path file : javaFiles(root)) hashes.put(root.relativize(file).toString().replace('\\', '/'),
                hash(Files.readAllBytes(file)));
        return hashes;
    }

    private static void appendHashes(StringBuilder target, String prefix, Map<String, String> hashes) {
        hashes.forEach((path, digest) -> target.append(prefix).append('.').append(path).append('=').append(digest)
                .append('\n'));
    }

    private static void writeSource(Path root, String relative, String source) throws IOException {
        Path path = root.resolve(relative);
        Files.createDirectories(path.getParent());
        Files.writeString(path, source, StandardCharsets.UTF_8);
    }

    private static String javaExecutable() {
        String executable = System.getProperty("os.name").toLowerCase().contains("win") ? "java.exe" : "java";
        return Path.of(System.getProperty("java.home"), "bin", executable).toString();
    }

    private static Map<String, String> controlledEnvironment() {
        Map<String, String> result = new TreeMap<>();
        if (System.getProperty("os.name").toLowerCase().contains("win")) {
            for (String key : List.of("SystemRoot", "WINDIR", "PATH")) {
                String value = System.getenv(key);
                if (value != null) result.put(key, value);
            }
        }
        return result;
    }

    private static String classHash(Class<?> type) {
        try (var input = type.getResourceAsStream(type.getSimpleName() + ".class")) {
            if (input == null) throw new AssertionError("compiled test class is missing: " + type.getName());
            return hash(input.readAllBytes());
        } catch (IOException error) {
            throw new AssertionError("could not read compiled test class: " + type.getName(), error);
        }
    }

    private static String hash(byte[] bytes) {
        try {
            return HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
        } catch (NoSuchAlgorithmException error) {
            throw new AssertionError("SHA-256 is unavailable", error);
        }
    }
}
