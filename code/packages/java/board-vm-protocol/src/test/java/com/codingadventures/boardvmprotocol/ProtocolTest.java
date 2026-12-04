package com.codingadventures.boardvmprotocol;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.Arrays;

/** Focused L0 tests for byte ownership, primitive bounds, CRC/COBS, and frames. */
public final class ProtocolTest {
    private ProtocolTest() {}

    static void register(Suite suite) {
        suite.add("crc16/published-check-string", ctx -> {
            expect(Crc16.compute("123456789".getBytes(java.nio.charset.StandardCharsets.US_ASCII))).toBe(0x29B1);
            return Verdict.PASS;
        });

        suite.add("uleb/u32-boundaries-and-nonminimal", ctx -> {
            expect(Uleb128.decodeU32(hex("7f"), 0, 1).value()).toBe(127L);
            expect(Uleb128.decodeU32(hex("8001"), 0, 2).value()).toBe(128L);
            expect(Uleb128.decodeU32(hex("ffffffff0f"), 0, 5).value()).toBe(0xFFFF_FFFFL);
            expect(Uleb128.decodeU32(hex("8000"), 0, 2).value()).toBe(0L);
            expect(Arrays.equals(Uleb128.encodeU32(0xFFFF_FFFFL), hex("ffffffff0f"))).toBeTrue();
            expectCategory(() -> Uleb128.decodeU32(hex("80"), 0, 1), "truncated_uleb");
            expectCategory(() -> Uleb128.decodeU32(hex("ffffffff1f"), 0, 5), "uleb_overflow");
            return Verdict.PASS;
        });

        suite.add("cobs/exact-terminal-boundaries", ctx -> {
            checkCobsRun(253, concat(new byte[]{(byte) 0xFE}, repeated((byte) 1, 253)));
            checkCobsRun(254, concat(new byte[]{(byte) 0xFF}, repeated((byte) 1, 254)));
            checkCobsRun(255, concat(new byte[]{(byte) 0xFF}, repeated((byte) 1, 254),
                    new byte[]{0x02, 0x01}));
            checkCobsRun(508, concat(new byte[]{(byte) 0xFF}, repeated((byte) 1, 254),
                    new byte[]{(byte) 0xFF}, repeated((byte) 1, 254)));
            expectCategory(() -> Cobs.decode(hex("00"), 0, 1, Limits.defaults()), "invalid_cobs");
            expectCategory(() -> Cobs.decode(hex("03 01"), 0, 2, Limits.defaults()), "invalid_cobs");
            Limits small = new Limits(4, 4, 4);
            expectCategory(() -> Cobs.encode(new byte[small.maxRawFrameBytes() + 1], 0,
                    small.maxRawFrameBytes() + 1, small), "limit_exceeded");
            return Verdict.PASS;
        });

        suite.add("uleb/five-byte-nonminimal-length-is-bounded-and-canonicalized", ctx -> {
            Limits limits = Limits.defaults();
            byte[] nonminimal = hex("01 00 80 00 00 80 80 80 80 00 d7 ac");
            Frame frame = FrameCodec.decodeRawFrame(nonminimal, 0, nonminimal.length, limits);
            expect(frame.payload().length).toBe(0);
            expect(Arrays.equals(FrameCodec.encodeRawFrame(frame, limits),
                    hex("01 00 80 00 00 00 88 96"))).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("frame/shared-hello-golden-and-round-trip", ctx -> {
            Limits limits = Limits.defaults();
            byte[] expectedWire = hex("13 01 01 01 34 12 0a 01 01 03 62 76 6d cd ab 34 12 19 49 00");
            byte[] expectedRaw = hex("01 01 01 34 12 0a 01 01 03 62 76 6d cd ab 34 12 19 49");
            Frame frame = FrameCodec.decodeFrame(expectedWire, 0, expectedWire.length, limits);
            expect(frame.version()).toBe(1);
            expect(frame.flags()).toBe(1);
            expect(frame.messageType()).toBe(1);
            expect(frame.requestId()).toBe(0x1234);
            expect(Arrays.equals(FrameCodec.encodeRawFrame(frame, limits), expectedRaw)).toBeTrue();
            expect(Arrays.equals(FrameCodec.encodeFrame(frame, limits), expectedWire)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("frame/version-and-flags-follow-crc", ctx -> {
            byte[] unsupported = hex("02 00 80 07 00 00 f8 dd");
            byte[] badCrcUnsupported = hex("02 00 80 07 00 00 f8 dc");
            byte[] reservedFlag = hex("01 10 80 07 00 00 42 17");
            expectCategory(() -> FrameCodec.decodeRawFrame(unsupported, 0, unsupported.length,
                    Limits.defaults()), "unsupported_version:2");
            expectCategory(() -> FrameCodec.decodeRawFrame(badCrcUnsupported, 0,
                    badCrcUnsupported.length, Limits.defaults()), "bad_crc");
            expectCategory(() -> FrameCodec.decodeRawFrame(reservedFlag, 0, reservedFlag.length,
                    Limits.defaults()), "reserved_flags:16");
            byte[] compressedFlag = hex("01 08 80 07 00 00 35 11");
            expectCategory(() -> FrameCodec.decodeRawFrame(compressedFlag, 0, compressedFlag.length,
                    Limits.defaults()), "reserved_flags:8");
            return Verdict.PASS;
        });

        suite.add("frame/defensive-copy-and-configured-limits", ctx -> {
            Limits limits = new Limits(4, 4, 4);
            byte[] source = new byte[]{1, 2, 3, 4};
            Frame frame = new Frame(1, 0, 128, 7, source, limits);
            source[0] = 99;
            byte[] exposed = frame.payload();
            exposed[1] = 99;
            expect(Arrays.equals(frame.payload(), new byte[]{1, 2, 3, 4})).toBeTrue();
            byte[] wire = FrameCodec.encodeFrame(frame, limits);
            Frame decoded = FrameCodec.decodeFrame(wire, 0, wire.length, limits);
            expect(Arrays.equals(decoded.payload(), new byte[]{1, 2, 3, 4})).toBeTrue();
            expectCategory(() -> new Frame(1, 0, 128, 7, new byte[5], limits), "limit_exceeded");
            expectCategory(() -> new Payloads.ProgramChunk(1, 0, new byte[5], limits), "limit_exceeded");
            expectCategory(() -> new Payloads.BytesValue(new byte[5], limits), "limit_exceeded");
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.BytesValue(new byte[4], limits), limits),
                    "limit_exceeded");
            expectCategory(() -> FrameCodec.decodeRawFrame(new byte[limits.maxRawFrameBytes() + 1],
                    0, limits.maxRawFrameBytes() + 1, limits), "limit_exceeded");
            return Verdict.PASS;
        });

        suite.add("frame/declared-length-body-bounds-before-allocation", ctx -> {
            Limits limits = new Limits(32, 4, 4);
            byte[] noBodyRaw = hex("01 00 80 01 00 05 00 00");
            int crc = Crc16.compute(noBodyRaw, 0, noBodyRaw.length - 2);
            noBodyRaw[noBodyRaw.length - 2] = (byte) crc;
            noBodyRaw[noBodyRaw.length - 1] = (byte) (crc >>> 8);
            expectCategory(() -> FrameCodec.decodeRawFrame(noBodyRaw, 0, noBodyRaw.length, limits),
                    "payload_length_mismatch");
            ByteReader reader = new ByteReader(hex("03"), 0, 1, limits);
            expectCategory(reader::readByteArray, "input_too_short");
            expectCategory(() -> new ByteReader(hex("03"), 0, 1, limits).readString(), "input_too_short");
            expect(ByteWriter.encodeUtf8("1234", limits).length).toBe(4);
            expectCategory(() -> ByteWriter.encodeUtf8("12345", limits), "limit_exceeded");
            return Verdict.PASS;
        });

        suite.add("frame/wire-input-caps-and-truncation", ctx -> {
            Limits limits = new Limits(4, 4, 4);
            expectCategory(() -> FrameCodec.decodeFrame(new byte[limits.maxWireFrameBytes() + 1], 0,
                    limits.maxWireFrameBytes() + 1, limits), "limit_exceeded");
            expectCategory(() -> FrameCodec.decodeFrame(new byte[0], 0, 0, limits), "input_too_short");
            expectCategory(() -> FrameCodec.decodeFrame(hex("13 01"), 0, 2, limits), "missing_terminator");
            return Verdict.PASS;
        });

        suite.add("headers/count-does-not-consume-or-allocate-elements", ctx -> {
            Limits limits = new Limits(32, 32, 1);
            byte[] caps = hex("00 00 00 00 00 00 00 00 00 01");
            Payloads.CapsReportHeader capsHeader = PayloadCodec.decodeCapsReportHeader(caps, limits);
            expect(capsHeader.capabilityCount()).toBe(1L);
            expect(capsHeader.bytesConsumed()).toBe(caps.length);
            byte[] run = new byte[14];
            run[13] = 1;
            Payloads.RunReportHeader runHeader = PayloadCodec.decodeRunReportHeader(run, limits);
            expect(runHeader.returnCount()).toBe(1L);
            expect(runHeader.bytesConsumed()).toBe(run.length);
            return Verdict.PASS;
        });

        suite.add("strings/strict-utf8-and-valid-scalar-edges", ctx -> {
            Limits limits = new Limits(32, 32, 32);
            String text = "A\uFFFD\u0000\uD83D\uDE00";
            byte[] encoded = ByteWriter.encodeUtf8(text, limits);
            ByteReader reader = new ByteReader(concat(Uleb128.encodeU32(encoded.length), encoded), 0,
                    Uleb128.encodeU32(encoded.length).length + encoded.length, limits);
            expect(reader.readString()).toBe(text);
            reader.requireEnd();
            expectCategory(() -> ByteWriter.encodeUtf8("\uD800", limits), "invalid_utf8");
            expectCategory(() -> ByteWriter.encodeUtf8("\uDC00", limits), "invalid_utf8");
            byte[] invalid = concat(new byte[]{0x01}, hex("c0 80"));
            expectCategory(() -> new ByteReader(invalid, 0, invalid.length, limits).readString(), "invalid_utf8");
            return Verdict.PASS;
        });
    }

    private static void checkCobsRun(int length, byte[] expected) {
        byte[] input = repeated((byte) 1, length);
        byte[] actual = Cobs.encode(input, 0, input.length, Limits.defaults());
        expect(Arrays.equals(actual, expected)).toBeTrue();
        expect(Arrays.equals(Cobs.decode(expected, 0, expected.length, Limits.defaults()), input)).toBeTrue();
    }

    private static void expectCategory(Runnable action, String category) {
        ProtocolException actual = null;
        try {
            action.run();
        } catch (ProtocolException error) {
            actual = error;
        }
        expect(actual == null ? null : actual.category()).toBe(category);
    }

    private static byte[] hex(String value) {
        String compact = value.replace(" ", "");
        byte[] bytes = new byte[compact.length() / 2];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) Integer.parseInt(compact.substring(i * 2, i * 2 + 2), 16);
        }
        return bytes;
    }

    private static byte[] repeated(byte value, int count) {
        byte[] bytes = new byte[count];
        Arrays.fill(bytes, value);
        return bytes;
    }

    private static byte[] concat(byte[]... parts) {
        int size = 0;
        for (byte[] part : parts) {
            size += part.length;
        }
        byte[] result = new byte[size];
        int cursor = 0;
        for (byte[] part : parts) {
            System.arraycopy(part, 0, result, cursor, part.length);
            cursor += part.length;
        }
        return result;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        CorpusConformance.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
