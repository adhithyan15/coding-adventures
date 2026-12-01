package com.codingadventures.canonicalcbor;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;

/** Executes every language-neutral CBR01 vector against the Java lane. */
public final class PortableConformanceTest {
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final HexFormat HEX = HexFormat.of();

    private PortableConformanceTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "exactPortableBytesMatchSharedOracle",
                PortableConformanceTest::exactPortableBytesMatchSharedOracle);
        test(suite, "unsignedMaximumUsesAllEightArgumentBytes",
                PortableConformanceTest::unsignedMaximumUsesAllEightArgumentBytes);
        test(suite, "errorsNeverReflectPayloadBytes",
                PortableConformanceTest::errorsNeverReflectPayloadBytes);
        test(suite, "publicValuesDefendBytesAndCheckedAppendPublishesAtomically",
                PortableConformanceTest::publicValuesDefendBytesAndCheckedAppendPublishesAtomically);
        test(suite, "textRejectsUnpairedSurrogatesWithoutReplacementEncoding",
                PortableConformanceTest::textRejectsUnpairedSurrogatesWithoutReplacementEncoding);
        test(suite, "oversizedUtf8IsRejectedBeforePublishing",
                PortableConformanceTest::oversizedUtf8IsRejectedBeforePublishing);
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

    private static <T extends Throwable> T expectThrows(
            Class<T> type, Expect.ThrowingRunnable action, String context) {
        Throwable caught = null;
        try {
            action.run();
        } catch (Throwable t) {
            caught = t;
        }
        if (caught == null) {
            throw new BootstrapAssertionError(
                    context + ": expected " + type.getName() + ", nothing thrown");
        }
        if (!type.isInstance(caught)) {
            throw new BootstrapAssertionError(
                    context + ": expected " + type.getName() + ", got " + caught.getClass().getName());
        }
        return type.cast(caught);
    }

    private static void expectBytes(byte[] expected, byte[] actual, String context) {
        try {
            expect(actual).toEqual(expected);
        } catch (BootstrapAssertionError e) {
            throw new BootstrapAssertionError(context + ": " + e.getMessage());
        }
    }

    static void exactPortableBytesMatchSharedOracle() throws Exception {
        JsonNode root = JSON.readTree(Files.readString(findFixture()));
        expect(root.path("schema_version").asInt()).toBe(1);
        expect(root.path("profile").asText()).toBe("rfc8949-section-4.2.3-length-first");
        expect(root.path("limits").path("max_nesting_depth").asInt())
                .toBe(CanonicalCbor.MAX_NESTING_DEPTH);
        expect(root.path("limits").path("max_encoded_bytes").asInt())
                .toBe(CanonicalCbor.MAX_ENCODED_BYTES);
        expect(root.path("cases").size()).toBe(55);

        for (JsonNode testCase : root.path("cases")) {
            String id = testCase.path("id").asText();
            String operation = testCase.path("operation").asText();
            String input = testCase.path("input").asText();
            String expected = testCase.path("expected").asText();
            switch (operation) {
                case "round-trip" -> {
                    CborValue value = CanonicalCbor.decode(fromHex(input));
                    expectBytes(fromHex(expected), CanonicalCbor.encodeChecked(value), id);
                }
                case "decode-error" -> {
                    byte[] wire = input.startsWith("nested-array-wire:")
                            ? nestedArrayWire(Integer.parseInt(input.substring(input.lastIndexOf(':') + 1)))
                            : fromHex(input);
                    assertError(expected, () -> CanonicalCbor.decode(wire), id);
                }
                case "encode-map" -> expectBytes(
                        fromHex(expected), CanonicalCbor.encodeChecked(mapValue(input)), id);
                case "generated-round-trip" -> expectBytes(
                        generatedWire(expected), CanonicalCbor.encodeChecked(generatedValue(input)), id);
                case "encode-error" -> {
                    CborValue value = input.equals("duplicate-map-key")
                            ? mapValue("6161=00;6161=01") : generatedValue(input);
                    assertError(expected, () -> CanonicalCbor.encodeChecked(value), id);
                    ByteArrayOutputStream destination = new ByteArrayOutputStream();
                    destination.write(0xaa);
                    assertError(expected, () -> CanonicalCbor.encodeIntoChecked(value, destination), id);
                    expectBytes(new byte[]{(byte) 0xaa}, destination.toByteArray(), id);
                }
                default -> throw new AssertionError(id + ": unknown operation");
            }
        }
    }

    static void unsignedMaximumUsesAllEightArgumentBytes() throws Exception {
        CborValue value = new CborValue.Unsigned(-1L);
        expect(CanonicalCbor.encodeChecked(value)).toEqual(fromHex("1bffffffffffffffff"));
        expect(CanonicalCbor.decode(fromHex("1bffffffffffffffff"))).toBe(value);
    }

    static void errorsNeverReflectPayloadBytes() {
        CborException error = expectThrows(
                CborException.class,
                () -> CanonicalCbor.decode(fromHex("63e298")),
                "errorsNeverReflectPayloadBytes");
        expect(error.id()).toBe("length-too-large");
        expect(error.getMessage().startsWith("canonical-cbor:")).toBeTrue();
        expect(error.getMessage().contains("e298")).toBeFalse();
    }

    static void publicValuesDefendBytesAndCheckedAppendPublishesAtomically() throws Exception {
        byte[] source = new byte[]{1, 2, 3};
        CborValue.Bytes value = new CborValue.Bytes(source);
        source[0] = 9;
        expect(value.value()).toEqual(new byte[]{1, 2, 3});
        expect(value).toBe(new CborValue.Bytes(new byte[]{1, 2, 3}));
        expect(value.hashCode()).toBe(new CborValue.Bytes(new byte[]{1, 2, 3}).hashCode());
        expect(value.toString()).toBe("Bytes[length=3]");

        ByteArrayOutputStream destination = new ByteArrayOutputStream();
        destination.write(0xaa);
        CanonicalCbor.encodeIntoChecked(new CborValue.Unsigned(24), destination);
        expect(destination.toByteArray()).toEqual(fromHex("aa1818"));
        expectThrows(
                IllegalArgumentException.class,
                () -> new CborException("unknown-id"),
                "unknown-id");
    }

    static void textRejectsUnpairedSurrogatesWithoutReplacementEncoding() throws Exception {
        expectThrows(
                IllegalArgumentException.class,
                () -> new CborValue.Text("\ud800"),
                "high-surrogate");
        expectThrows(
                IllegalArgumentException.class,
                () -> new CborValue.Text("\udc00"),
                "low-surrogate");
        expect(CanonicalCbor.encodeChecked(new CborValue.Text("\ud83d\ude00")))
                .toEqual(fromHex("64f09f9880"));
    }

    static void oversizedUtf8IsRejectedBeforePublishing() {
        CborValue.Text value = new CborValue.Text("\u0800".repeat(400_000));
        assertError("encode-too-large", () -> CanonicalCbor.encodeChecked(value), "large-text");
        ByteArrayOutputStream destination = new ByteArrayOutputStream();
        destination.write(0xaa);
        assertError("encode-too-large",
                () -> CanonicalCbor.encodeIntoChecked(value, destination), "large-text-append");
        expect(destination.toByteArray()).toEqual(new byte[]{(byte) 0xaa});
    }

    private static void assertError(String id, Expect.ThrowingRunnable action, String caseId) {
        CborException error = expectThrows(CborException.class, action, caseId);
        if (!id.equals(error.id())) {
            throw new BootstrapAssertionError(
                    caseId + ": expected error id " + id + ", got " + error.id());
        }
        if (!error.getMessage().startsWith("canonical-cbor:")) {
            throw new BootstrapAssertionError(
                    caseId + ": expected canonical-cbor prefix, got " + error.getMessage());
        }
    }

    private static CborValue mapValue(String specification) throws CborException {
        List<CborValue.MapEntry> entries = new ArrayList<>();
        for (String fragment : specification.split(";")) {
            String[] pair = fragment.split("=", 2);
            entries.add(new CborValue.MapEntry(
                    CanonicalCbor.decode(fromHex(pair[0])),
                    CanonicalCbor.decode(fromHex(pair[1]))));
        }
        return new CborValue.Map(entries);
    }

    private static CborValue generatedValue(String specification) {
        if (specification.startsWith("nested-array:")) {
            int depth = Integer.parseInt(specification.substring(specification.lastIndexOf(':') + 1));
            CborValue value = CborValue.Null.INSTANCE;
            for (int i = 0; i < depth; i++) {
                value = new CborValue.Array(List.of(value));
            }
            return value;
        }
        String[] parts = specification.split(":");
        byte[] bytes = new byte[Integer.parseInt(parts[1])];
        java.util.Arrays.fill(bytes, fromHex(parts[2])[0]);
        return new CborValue.Bytes(bytes);
    }

    private static byte[] generatedWire(String specification) {
        if (specification.startsWith("wire:nested-array:")) {
            return nestedArrayWire(Integer.parseInt(specification.substring(specification.lastIndexOf(':') + 1)));
        }
        String[] parts = specification.split(":");
        int length = Integer.parseInt(parts[2]);
        ByteArrayOutputStream output = new ByteArrayOutputStream(length + 9);
        if (length <= 23) {
            output.write(0x40 | length);
        } else if (length <= 0xff) {
            output.write(0x58);
            output.write(length);
        } else if (length <= 0xffff) {
            output.write(0x59);
            output.write(length >>> 8);
            output.write(length);
        } else {
            output.write(0x5a);
            output.write(length >>> 24);
            output.write(length >>> 16);
            output.write(length >>> 8);
            output.write(length);
        }
        byte repeated = fromHex(parts[3])[0];
        for (int i = 0; i < length; i++) {
            output.write(repeated);
        }
        return output.toByteArray();
    }

    private static byte[] nestedArrayWire(int depth) {
        byte[] wire = new byte[depth + 1];
        java.util.Arrays.fill(wire, 0, depth, (byte) 0x81);
        wire[depth] = (byte) 0xf6;
        return wire;
    }

    private static byte[] fromHex(String value) {
        return HEX.parseHex(value);
    }

    private static Path findFixture() throws IOException {
        Path directory = Path.of("").toAbsolutePath();
        while (directory != null) {
            Path candidate = directory.resolve("code/specs/fixtures/canonical-cbor-v1/cases.json");
            if (Files.isRegularFile(candidate)) {
                return candidate;
            }
            directory = directory.getParent();
        }
        throw new IOException("canonical-cbor-v1 fixture not found");
    }
}
