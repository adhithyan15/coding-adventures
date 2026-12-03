package com.codingadventures.sha512;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CharsetDecoder;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.Random;
import java.util.regex.Pattern;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class Sha512Test {

    private static final Pattern ID_PATTERN = Pattern.compile("^[a-z0-9]+(?:-[a-z0-9]+)*$");
    private static final Pattern HEX_LOWER_PATTERN = Pattern.compile("^[0-9a-f]*$");
    private static final Pattern DIGEST_HEX_PATTERN = Pattern.compile("^[0-9a-f]{128}$");
    private static final Pattern WORD64_HEX_PATTERN = Pattern.compile("^[0-9a-f]{16}$");
    private static final Pattern CHUNKS_CSV_PATTERN = Pattern.compile("^[1-9][0-9]*(?:,[1-9][0-9]*)*$");

    private Sha512Test() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static <E extends Throwable> E expectThrows(
            Class<E> expectedType, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            if (expectedType.isInstance(t)) {
                return expectedType.cast(t);
            }
            throw new BootstrapAssertionError(
                "expected exception of type "
                    + expectedType.getName()
                    + ", got "
                    + t.getClass().getName());
        }
        throw new BootstrapAssertionError(
            "expected exception of type " + expectedType.getName() + ", but nothing was thrown");
    }

    private static void checkEquals(int expected, int actual, String message) {
        if (expected != actual) {
            throw new BootstrapAssertionError(message + ": expected " + expected + ", got " + actual);
        }
    }

    private static File findFixturesFile() {
        File current = new File(System.getProperty("user.dir"));
        for (int i = 0; i < 10; i++) {
            if (current == null) {
                break;
            }
            File candidate = new File(current, "code/specs/fixtures/sha512-v1/cases.txt");
            if (candidate.exists() && candidate.isFile()) {
                return candidate;
            }
            File candidate2 = new File(current, "fixtures/sha512-v1/cases.txt");
            if (candidate2.exists() && candidate2.isFile()) {
                return candidate2;
            }
            current = current.getParentFile();
        }
        throw new IllegalStateException("Could not find sha512-v1/cases.txt");
    }

    private static String readBoundedCorpus(File file, int maxBytes) throws IOException {
        byte[] buf = new byte[maxBytes + 1];
        int total = 0;
        try (FileInputStream in = new FileInputStream(file)) {
            int read;
            while ((read = in.read(buf, total, buf.length - total)) > 0) {
                total += read;
                if (total > maxBytes) {
                    throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_OVERSIZED);
                }
            }
        }
        if (total < 1 || total > maxBytes) {
            throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_OVERSIZED);
        }
        CharsetDecoder decoder = StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT);
        try {
            return decoder.decode(ByteBuffer.wrap(buf, 0, total)).toString();
        } catch (CharacterCodingException e) {
            throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED, e);
        }
    }

    private static void parseCorpus(String content) {
        String[] lines = content.split("\r?\n");
        int rowCount = 0;
        int vCount = 0;
        int lCount = 0;

        for (String line : lines) {
            String trimmed = line.trim();
            if (trimmed.isEmpty() || trimmed.startsWith("#")) {
                continue;
            }
            rowCount++;
            String[] parts = trimmed.split("\\|", -1);
            if (parts.length != 5) {
                throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
            }
            String tag = parts[0];
            String id = parts[1];
            if (!ID_PATTERN.matcher(id).matches()) {
                throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
            }

            if ("V".equals(tag)) {
                vCount++;
                String inputHex = parts[2];
                String chunkCsv = parts[3];
                String expectedDigestHex = parts[4];

                if (!HEX_LOWER_PATTERN.matcher(inputHex).matches()
                        || (inputHex.length() % 2 != 0)
                        || inputHex.length() > 8192) {
                    throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                }
                if (!DIGEST_HEX_PATTERN.matcher(expectedDigestHex).matches()) {
                    throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                }
                byte[] input = inputHex.isEmpty() ? new byte[0] : HexFormat.of().parseHex(inputHex);
                if (input.length == 0) {
                    if (!chunkCsv.isEmpty()) {
                        throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                    }
                } else {
                    if (chunkCsv.isEmpty() || !CHUNKS_CSV_PATTERN.matcher(chunkCsv).matches()) {
                        throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                    }
                    String[] chunks = chunkCsv.split(",");
                    if (chunks.length > 64) {
                        throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                    }
                    int sum = 0;
                    for (String chunkStr : chunks) {
                        sum += Integer.parseInt(chunkStr);
                    }
                    if (sum != input.length) {
                        throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                    }
                }

                // Verify one-shot and streaming
                byte[] digest = Sha512.sha512(input);
                expect(digest.length).toBe(64);
                expect(HexFormat.of().formatHex(digest)).toBe(expectedDigestHex);
                expect(Sha512.sha512Hex(input)).toBe(expectedDigestHex);

                Sha512.Hasher hasher = Sha512.create();
                if (!chunkCsv.isEmpty()) {
                    int offset = 0;
                    for (String chunkStr : chunkCsv.split(",")) {
                        int size = Integer.parseInt(chunkStr);
                        hasher.update(Arrays.copyOfRange(input, offset, offset + size));
                        offset += size;
                    }
                } else {
                    hasher.update(input);
                }
                expect(hasher.hexDigest()).toBe(expectedDigestHex);
            } else if ("L".equals(tag)) {
                lCount++;
                String highStr = parts[2];
                String lowStr = parts[3];
                String expected = parts[4];

                if (!WORD64_HEX_PATTERN.matcher(highStr).matches()
                        || !WORD64_HEX_PATTERN.matcher(lowStr).matches()) {
                    throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                }
                long high = Long.parseUnsignedLong(highStr, 16);
                long low = Long.parseUnsignedLong(lowStr, 16);

                if ("ERROR".equals(expected)) {
                    Sha512Exception ex = expectThrows(
                        Sha512Exception.class, () -> Sha512.encodeBitLength(high, low));
                    expect(ex.getMessage()).toBe(Sha512Messages.ERR_MESSAGE_TOO_LONG);
                    expect(ex.getCode()).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG);
                } else {
                    if (!HEX_LOWER_PATTERN.matcher(expected).matches() || expected.length() != 32) {
                        throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
                    }
                    byte[] encoded = Sha512.encodeBitLength(high, low);
                    expect(encoded.length).toBe(16);
                    expect(HexFormat.of().formatHex(encoded)).toBe(expected);
                }
            } else {
                throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
            }
        }

        if (rowCount < 1 || rowCount > 64) {
            throw new IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED);
        }
        checkEquals(9, vCount, "Corpus must have exactly 9 V rows");
        checkEquals(6, lCount, "Corpus must have exactly 6 L rows");
    }

    static void register(Suite suite) {
        suite.add("sha512/neutral_conformance_corpus", ctx -> {
            File fixtureFile = findFixturesFile();
            String content;
            try {
                content = readBoundedCorpus(fixtureFile, 4096);
            } catch (IOException e) {
                throw new BootstrapAssertionError("failed reading corpus: " + e.getMessage());
            }
            parseCorpus(content);
            return Verdict.PASS;
        });

        suite.add("sha512/corpus_reader_fails_closed_on_oversized", ctx -> {
            try {
                File dummy = File.createTempFile("oversized", ".txt");
                dummy.deleteOnExit();
                Files.write(dummy.toPath(), new byte[4097]);
                expectThrows(IllegalArgumentException.class, () -> readBoundedCorpus(dummy, 4096));

                File empty = File.createTempFile("empty", ".txt");
                empty.deleteOnExit();
                expectThrows(IllegalArgumentException.class, () -> readBoundedCorpus(empty, 4096));
            } catch (IOException e) {
                throw new BootstrapAssertionError("temp file failure: " + e.getMessage());
            }
            return Verdict.PASS;
        });

        suite.add("sha512/corpus_reader_fails_closed_on_malformed_rows", ctx -> {
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("X|unknown|1234|1|digest\n"));
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("V|id|1234\n"));
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("V|id|AB|1|" + "0".repeat(128) + "\n"));
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("V|id|aa|1|" + "A".repeat(128) + "\n"));
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("V|id|aabb|1|" + "0".repeat(128) + "\n"));
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("V|ID_UPPER|aa|1|" + "0".repeat(128) + "\n"));
            expectThrows(
                IllegalArgumentException.class,
                () -> parseCorpus("L|id|000000000000000A|0000000000000000|00000000000000000000000000000000\n"));
            expectThrows(IllegalArgumentException.class, () -> parseCorpus("L|id|0|0|ERROR\n"));
            return Verdict.PASS;
        });

        // ─── 6-Class SHA-512 Resilience Showcase ─────────────────────────────

        suite.add("sha512/cve_class1_counter_wraparound_past_61_bits", ctx -> {
            long lowOverflow = 0x2000_0000_0000_0001L; // > 2^61 bytes
            byte[] encoded = Sha512.encodeBitLength(0L, lowOverflow);
            expect(HexFormat.of().formatHex(encoded)).toBe("00000000000000010000000000000008");

            byte[] encodedHigh = Sha512.encodeBitLength(1L, 0L);
            expect(HexFormat.of().formatHex(encodedHigh)).toBe("00000000000000080000000000000000");
            return Verdict.PASS;
        });

        suite.add("sha512/cve_class2_fips_overflow_failure_atomicity", ctx -> {
            Sha512.Hasher hasher = Sha512.create();
            hasher.update(new byte[] {1, 2, 3});
            String hexBefore = hasher.hexDigest();

            Sha512Exception ex = expectThrows(
                Sha512Exception.class, () -> Sha512.encodeBitLength(0x2000_0000_0000_0000L, 0L));
            expect(ex.getCode()).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG);

            expect(hasher.hexDigest()).toBe(hexBefore);
            hasher.update(new byte[] {4, 5, 6});
            expect(hasher.hexDigest()).not().toBe(hexBefore);

            Sha512.Hasher carryHasher = Sha512.create();
            carryHasher.setByteCountersForTesting(0L, -2L);
            carryHasher.update(new byte[] {1, 2, 3});
            expect(carryHasher.hexDigest()).toBeNotNull();

            Sha512.Hasher overflowHasher = Sha512.create();
            overflowHasher.update(new byte[] {9, 8, 7});
            overflowHasher.setByteCountersForTesting(0x1FFF_FFFF_FFFF_FFFFL, -1L);
            String snap = overflowHasher.hexDigest();

            Sha512Exception ofEx = expectThrows(
                Sha512Exception.class, () -> overflowHasher.update(new byte[] {1}));
            expect(ofEx.getCode()).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG);
            expect(overflowHasher.hexDigest()).toBe(snap);
            return Verdict.PASS;
        });

        suite.add("sha512/cve_class3_padding_boundary_splits", ctx -> {
            MessageDigest std;
            try {
                std = MessageDigest.getInstance("SHA-512");
            } catch (NoSuchAlgorithmException e) {
                throw new BootstrapAssertionError("SHA-512 unavailable: " + e.getMessage());
            }

            for (int boundary : new int[] {111, 112, 127, 128, 129, 239, 240, 255, 256, 257}) {
                byte[] data = new byte[boundary];
                for (int i = 0; i < boundary; i++) {
                    data[i] = (byte) (i * 31 + 7);
                }
                byte[] expected = std.digest(data);
                byte[] actual = Sha512.sha512(data);
                expect(actual).toEqual(expected);
            }
            return Verdict.PASS;
        });

        suite.add("sha512/cve_class4_buffer_aliasing_and_continuation", ctx -> {
            byte[] input = new byte[] {10, 20, 30, 40};
            Sha512.Hasher hasher = Sha512.create();
            hasher.update(input);

            input[0] = 99;
            String snapshot1 = hasher.hexDigest();

            hasher.update(new byte[] {50, 60});
            String snapshot2 = hasher.hexDigest();
            expect(snapshot2).not().toBe(snapshot1);

            Sha512.Hasher copy = hasher.copy();
            expect(copy.hexDigest()).toBe(snapshot2);
            copy.update(new byte[] {70});
            expect(copy.hexDigest()).not().toBe(hasher.hexDigest());
            return Verdict.PASS;
        });

        suite.add("sha512/cve_class5_fail_closed_on_null_and_overflow_safe_bounds", ctx -> {
            Sha512.Hasher hasher = Sha512.create();
            hasher.update(new byte[] {1, 2, 3});
            String before = hasher.hexDigest();

            NullPointerException npe = expectThrows(
                NullPointerException.class, () -> hasher.update(null, 0, 0));
            expect(npe.getMessage()).toBe(Sha512Messages.ERR_NULL_DATA);

            byte[] testData = new byte[] {1, 2, 3, 4};
            IndexOutOfBoundsException ioobe = expectThrows(
                IndexOutOfBoundsException.class,
                () -> hasher.update(testData, 1, Integer.MAX_VALUE));
            expect(ioobe.getMessage()).toBe(Sha512Messages.ERR_INDEX_OUT_OF_BOUNDS);
            expect(hasher.hexDigest()).toBe(before);

            expectThrows(IndexOutOfBoundsException.class, () -> hasher.update(testData, -1, 1));
            expectThrows(IndexOutOfBoundsException.class, () -> hasher.update(testData, 5, 1));
            expectThrows(IndexOutOfBoundsException.class, () -> hasher.update(testData, 0, 10));
            return Verdict.PASS;
        });

        suite.add("sha512/cve_class6_payload_blind_error_diagnostics", ctx -> {
            Sha512Exception ex = expectThrows(
                Sha512Exception.class, () -> Sha512.encodeBitLength(0xE000_0000_0000_0000L, 0L));
            expect(ex.getMessage()).toBe(Sha512Messages.ERR_MESSAGE_TOO_LONG);
            expect(ex.getCode()).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG);
            expect(ex.getMessage().contains("0xE000")).toBeFalse();
            return Verdict.PASS;
        });

        // ─── Multi-chunk Streaming Cross-check & 10,000-Iteration Fuzz ───────

        suite.add("sha512/multi_chunk_against_java_security_message_digest", ctx -> {
            MessageDigest std;
            try {
                std = MessageDigest.getInstance("SHA-512");
            } catch (NoSuchAlgorithmException e) {
                throw new BootstrapAssertionError("SHA-512 unavailable: " + e.getMessage());
            }
            Random prng = new Random(0x5EED512L);

            for (int len : new int[] {0, 1, 16, 64, 127, 128, 129, 256, 1000, 4096}) {
                byte[] data = new byte[len];
                prng.nextBytes(data);

                std.reset();
                std.update(data);
                byte[] expected = std.digest();

                Sha512.Hasher hasher = Sha512.create();
                int offset = 0;
                while (offset < len) {
                    int chunkSize = Math.min(len - offset, prng.nextInt(64) + 1);
                    hasher.update(data, offset, chunkSize);
                    offset += chunkSize;
                }
                byte[] actual = hasher.digest();
                expect(actual).toEqual(expected);
            }
            return Verdict.PASS;
        });

        suite.add("sha512/deterministic_fuzz_loop_10k_iterations", ctx -> {
            MessageDigest std;
            try {
                std = MessageDigest.getInstance("SHA-512");
            } catch (NoSuchAlgorithmException e) {
                throw new BootstrapAssertionError("SHA-512 unavailable: " + e.getMessage());
            }
            Random prng = new Random(0xDEADBEEF512L);

            for (int iter = 0; iter < 10_000; iter++) {
                int len = prng.nextInt(300);
                byte[] data = new byte[len];
                prng.nextBytes(data);

                std.reset();
                std.update(data);
                byte[] expected = std.digest();

                Sha512.Hasher hasher = Sha512.create();
                int offset = 0;
                while (offset < len) {
                    int chunkSize = Math.min(len - offset, prng.nextInt(50) + 1);
                    hasher.update(data, offset, chunkSize);
                    offset += chunkSize;
                }
                expect(hasher.digest()).toEqual(expected);
            }
            return Verdict.PASS;
        });

        suite.add("sha512/copy_constructor_null_check", ctx -> {
            expectThrows(NullPointerException.class, () -> new Sha512.Hasher(null));
            return Verdict.PASS;
        });

        suite.add("sha512/messages_coverage_and_empty_update", ctx -> {
            for (Sha512ErrorCode code : Sha512ErrorCode.values()) {
                expect(Sha512Messages.messageFor(code)).toBeNotNull();
            }
            expect(Sha512Messages.messageFor(null)).toBe(Sha512Messages.ERR_UNKNOWN);

            Sha512.Hasher hasher = Sha512.create();
            hasher.update(new byte[] {1, 2, 3});
            hasher.update(new byte[] {4, 5, 6}, 0, 0);
            expect(hasher.hexDigest()).toBe(Sha512.sha512Hex(new byte[] {1, 2, 3}));
            return Verdict.PASS;
        });
    }
}
