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

        suite.add("oracle/all-crc-octets-and-hello-ack-version-bytes", ctx -> {
            for (int octet = 0; octet <= 0xFF; octet++) {
                byte[] one = new byte[]{(byte) octet};
                expect(Crc16.compute(one)).toBe(referenceCrc16(one));

                Payloads.HelloAck ack = new Payloads.HelloAck(octet, "b", "r",
                        0xFFFF_FFFFL, 0x1234_5678L, 128);
                byte[] encoded = PayloadCodec.encodeHelloAck(ack, Limits.defaults());
                expect(PayloadCodec.decodeHelloAck(encoded, Limits.defaults())).toBe(ack);
            }
            return Verdict.PASS;
        });

        suite.add("slices/checked-payload-extents-and-relative-header-consumption", ctx -> {
            Limits limits = Limits.defaults();
            Payloads.Hello hello = new Payloads.Hello(1, 1, "slice", 0xFFFF_FFFFL);
            byte[] helloBytes = PayloadCodec.encodeHello(hello, limits);
            byte[] surrounded = new byte[helloBytes.length + 4];
            surrounded[0] = 0x55;
            surrounded[surrounded.length - 1] = 0x66;
            System.arraycopy(helloBytes, 0, surrounded, 2, helloBytes.length);
            expect(PayloadCodec.decodeHello(surrounded, 2, helloBytes.length, limits)).toBe(hello);

            Payloads.CapsReportHeader caps = new Payloads.CapsReportHeader("board", "runtime",
                    65535, 8, 4, true, 1, 0);
            byte[] header = PayloadCodec.encodeCapsReportHeader(caps, limits);
            byte[] withBody = new byte[header.length + 2];
            System.arraycopy(header, 0, withBody, 1, header.length);
            withBody[1 + header.length] = 0x7F;
            Payloads.CapsReportHeader parsed = PayloadCodec.decodeCapsReportHeader(withBody, 1,
                    header.length + 1, limits);
            expect(parsed.bytesConsumed()).toBe(header.length);
            expect(parsed.capabilityCount()).toBe(1L);

            byte[] value = PayloadCodec.encodeValue(new Payloads.U32Value(0xFEDC_BA98L), limits);
            byte[] valueSlice = new byte[value.length + 2];
            System.arraycopy(value, 0, valueSlice, 1, value.length);
            expect(PayloadCodec.decodeValue(valueSlice, 1, value.length, limits))
                    .toBe(new Payloads.U32Value(0xFEDC_BA98L));

            expectCategory(() -> PayloadCodec.decodeProgramEnd(surrounded, -1, 2, limits),
                    "invalid_argument");
            expectCategory(() -> PayloadCodec.decodeProgramEnd(surrounded, 2, Integer.MAX_VALUE, limits),
                    "invalid_argument");
            expectCategory(() -> PayloadCodec.decodeProgramEnd(surrounded, Integer.MAX_VALUE, 4, limits),
                    "invalid_argument");
            expectCategory(() -> PayloadCodec.decodeValue(null, limits), "invalid_argument");
            return Verdict.PASS;
        });

        suite.add("slices/every-payload-decoder-accepts-a-surrounded-slice", ctx -> {
            Limits limits = Limits.defaults();
            Payloads.HelloAck helloAck = new Payloads.HelloAck(255, "board", "runtime", 7, 9, 128);
            byte[] helloAckBytes = PayloadCodec.encodeHelloAck(helloAck, limits);
            expect(PayloadCodec.decodeHelloAck(slice(helloAckBytes), 1, helloAckBytes.length, limits))
                    .toBe(helloAck);

            for (int flags : new int[]{0x8008, 0x800B}) {
                Payloads.CapabilityDescriptor expected = new Payloads.CapabilityDescriptor(7, 1, flags, "store");
                byte[] encoded = PayloadCodec.encodeCapability(expected, limits);
                expect(PayloadCodec.decodeCapability(slice(encoded), 1, encoded.length, limits)).toBe(expected);
            }
            Payloads.CapsReportHeader caps = new Payloads.CapsReportHeader("b", "r", 1024, 16,
                    8, true, 2, 0);
            byte[] capsBytes = PayloadCodec.encodeCapsReportHeader(caps, limits);
            expect(PayloadCodec.decodeCapsReportHeader(slice(capsBytes), 1, capsBytes.length, limits)
                    .capabilityCount()).toBe(2L);

            Payloads.ProgramBegin begin = new Payloads.ProgramBegin(2, 1, 65535, 0xDEAD_BEEFL);
            byte[] beginBytes = PayloadCodec.encodeProgramBegin(begin, limits);
            expect(PayloadCodec.decodeProgramBegin(slice(beginBytes), 1, beginBytes.length, limits)).toBe(begin);
            Payloads.ProgramChunk chunk = new Payloads.ProgramChunk(2, 0xFFFF_FFFFL,
                    new byte[]{1, 0, 2}, limits);
            byte[] chunkBytes = PayloadCodec.encodeProgramChunk(chunk, limits);
            expect(PayloadCodec.decodeProgramChunk(slice(chunkBytes), 1, chunkBytes.length, limits)).toBe(chunk);
            Payloads.ProgramEnd end = new Payloads.ProgramEnd(2);
            byte[] endBytes = PayloadCodec.encodeProgramEnd(end, limits);
            expect(PayloadCodec.decodeProgramEnd(slice(endBytes), 1, endBytes.length, limits)).toBe(end);

            Payloads.RunRequest request = new Payloads.RunRequest(2, 3, 10, 20);
            byte[] requestBytes = PayloadCodec.encodeRunRequest(request, limits);
            expect(PayloadCodec.decodeRunRequest(slice(requestBytes), 1, requestBytes.length, limits)).toBe(request);
            Payloads.RunReportHeader report = new Payloads.RunReportHeader(2, 4, 5, 6, 7, 8, 1, 0);
            byte[] reportBytes = PayloadCodec.encodeRunReportHeader(report, limits);
            Payloads.RunReportHeader decodedReport = PayloadCodec.decodeRunReportHeader(
                    slice(reportBytes), 1, reportBytes.length, limits);
            expect(decodedReport.programId()).toBe(report.programId());
            expect(decodedReport.bytesConsumed()).toBe(reportBytes.length);

            Payloads.StoreProgram store = new Payloads.StoreProgram(2, 3, 2);
            byte[] storeBytes = PayloadCodec.encodeStoreProgram(store, limits);
            expect(PayloadCodec.decodeStoreProgram(slice(storeBytes), 1, storeBytes.length, limits)).toBe(store);
            Payloads.ErrorPayload error = new Payloads.ErrorPayload(1, 2, 3, 4, "e");
            byte[] errorBytes = PayloadCodec.encodeError(error, limits);
            expect(PayloadCodec.decodeError(slice(errorBytes), 1, errorBytes.length, limits)).toBe(error);
            Payloads.Nonce ping = new Payloads.Nonce(0xFFFF_FFFFL);
            byte[] pingBytes = PayloadCodec.encodePing(ping, limits);
            expect(PayloadCodec.decodePing(slice(pingBytes), 1, pingBytes.length, limits)).toBe(ping);
            expect(PayloadCodec.decodePong(slice(pingBytes), 1, pingBytes.length, limits)).toBe(ping);
            byte[] valueBytes = PayloadCodec.encodeValue(new Payloads.StringValue("slice"), limits);
            expect(PayloadCodec.decodeValue(slice(valueBytes), 1, valueBytes.length, limits))
                    .toBe(new Payloads.StringValue("slice"));
            return Verdict.PASS;
        });

        suite.add("arguments/public-typed-errors-before-encoding", ctx -> {
            Limits limits = Limits.defaults();
            expectCategory(() -> new Limits(-1, 0, 0), "out_of_range");
            expectCategory(() -> new Limits(1, 2, 0), "out_of_range");
            expectCategory(() -> new Limits(65536, 0, 0), "out_of_range");
            expectCategory(() -> new Limits(0, 0, -1), "out_of_range");
            Limits empty = new Limits(0, 0, 0);
            expect(empty.maxCollectionElements()).toBe(0);
            expect(empty.maxRawFrameBytes()).toBe(12);
            expect(empty.maxWireFrameBytes()).toBe(14);
            expectCategory(() -> Uleb128.decodeU32(null, 0, 0), "invalid_argument");
            expectCategory(() -> Uleb128.decodeU32(new byte[]{1}, -1, 1), "invalid_argument");
            expectCategory(() -> Uleb128.decodeU32(new byte[]{1}, 0, 2), "invalid_argument");
            expectCategory(() -> Uleb128.encodeU32(-1), "out_of_range");
            expectCategory(() -> new ByteWriter(null), "invalid_argument");
            expectCategory(() -> Cobs.decode(new byte[0], 0, 0, null), "invalid_argument");
            expectCategory(() -> Cobs.decode(new byte[0], 0, 0, limits), "invalid_cobs");
            expectCategory(() -> Cobs.decode(hex("02 00"), 0, 2, limits), "invalid_cobs");
            expectCategory(() -> Cobs.decode(concat(new byte[]{0x0E}, repeated((byte) 1, 13)),
                    0, 14, empty), "limit_exceeded");
            expectCategory(() -> Cobs.decode(repeated((byte) 1, 14), 0, 14, empty),
                    "limit_exceeded");
            expectCategory(() -> new Frame(1, 0, 1, 0, null, limits), "invalid_argument");
            expectCategory(() -> new Frame(1, 0, 1, 0, new byte[0], null), "invalid_argument");
            expectCategory(() -> new Frame(256, 0, 1, 0, new byte[0], limits), "out_of_range");
            expectCategory(() -> new Frame(1, 0, 1, 65536, new byte[0], limits), "out_of_range");
            expectCategory(() -> PayloadCodec.encodeCapability(null, limits), "invalid_argument");
            expectCategory(() -> PayloadCodec.encodeProgramBegin(null, limits), "invalid_argument");
            expectCategory(() -> PayloadCodec.encodeRunRequest(null, limits), "invalid_argument");
            expectCategory(() -> PayloadCodec.encodeRunReportHeader(null, limits), "invalid_argument");
            expectCategory(() -> PayloadCodec.encodeStoreProgram(null, limits), "invalid_argument");
            expectCategory(() -> PayloadCodec.encodeCapability(new Payloads.CapabilityDescriptor(1, 1,
                    0x1_0000, "x"), limits), "out_of_range");
            expectCategory(() -> PayloadCodec.encodeProgramBegin(new Payloads.ProgramBegin(1, -1, 0, 0), limits),
                    "out_of_range");
            expectCategory(() -> PayloadCodec.encodeRunRequest(new Payloads.RunRequest(1, 256, 0, 0), limits),
                    "out_of_range");
            expectCategory(() -> PayloadCodec.encodeRunReportHeader(new Payloads.RunReportHeader(1, -1,
                    0, 0, 0, 0, 0, 0), limits), "out_of_range");
            expectCategory(() -> PayloadCodec.encodeStoreProgram(new Payloads.StoreProgram(1, 0, -1), limits),
                    "out_of_range");
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.U8Value(-1), limits), "out_of_range");
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.U16Value(65536), limits), "out_of_range");
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.U32Value(0x1_0000_0000L), limits),
                    "out_of_range");
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.StringValue("\uD800"), limits),
                    "invalid_utf8");
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.StringValue("abc"),
                    new Limits(8, 2, 0)), "limit_exceeded");
            byte[] invalidSurrogate = hex("08 03 ED A0 80");
            expectCategory(() -> PayloadCodec.decodeValue(invalidSurrogate, limits), "invalid_utf8");
            byte[] truncatedUtf8 = hex("08 02 E2 82");
            expectCategory(() -> PayloadCodec.decodeValue(truncatedUtf8, limits), "invalid_utf8");
            Payloads.StringValue replacement = new Payloads.StringValue("\uFFFD\u0000\uD83D\uDE00");
            expect(PayloadCodec.decodeValue(PayloadCodec.encodeValue(replacement, limits), limits))
                    .toBe(replacement);
            return Verdict.PASS;
        });

        suite.add("ownership-and-aggregate-budget/immutable-variable-values", ctx -> {
            Limits limits = new Limits(8, 8, 8);
            byte[] source = new byte[]{1, 2, 3};
            Payloads.BytesValue value = new Payloads.BytesValue(source, limits);
            source[0] = 9;
            byte[] exposed = value.value();
            exposed[1] = 9;
            expect(Arrays.equals(value.value(), new byte[]{1, 2, 3})).toBeTrue();
            byte[] chunkSource = new byte[]{7};
            Payloads.ProgramChunk chunk = new Payloads.ProgramChunk(1, 0, chunkSource, limits);
            chunkSource[0] = 9;
            byte[] chunkExposed = chunk.bytes();
            chunkExposed[0] = 8;
            expect(Arrays.equals(chunk.bytes(), new byte[]{7})).toBeTrue();
            byte[] returned = PayloadCodec.encodeProgramChunk(chunk, limits);
            returned[0] = 0;
            expect(PayloadCodec.decodeProgramChunk(PayloadCodec.encodeProgramChunk(chunk, limits), limits))
                    .toBe(chunk);
            expectCategory(() -> PayloadCodec.encodeProgramChunk(
                    new Payloads.ProgramChunk(1, 0, new byte[]{1, 2}, limits), limits), "limit_exceeded");
            byte[] longChunkBytes = repeated((byte) 0xA5, 128);
            Limits exactBoundary = new Limits(136, 136, 8);
            Payloads.ProgramChunk longChunk = new Payloads.ProgramChunk(0x1234, 0x89AB_CDEFL,
                    longChunkBytes, exactBoundary);
            byte[] expectedWire = concat(hex("34 12 EF CD AB 89 80 01"), longChunkBytes);
            byte[] actualWire = PayloadCodec.encodeProgramChunk(longChunk, exactBoundary);
            expect(Arrays.equals(actualWire, expectedWire)).toBeTrue();
            expect(PayloadCodec.decodeProgramChunk(actualWire, exactBoundary)).toBe(longChunk);
            Limits oneBelowEncodedBoundary = new Limits(135, 135, 8);
            expectCategory(() -> PayloadCodec.encodeProgramChunk(new Payloads.ProgramChunk(0x1234,
                    0x89AB_CDEFL, longChunkBytes, oneBelowEncodedBoundary), oneBelowEncodedBoundary),
                    "limit_exceeded");
            Limits aggregateLimit = new Limits(4, 4, 8);
            expectCategory(() -> PayloadCodec.encodeValue(new Payloads.BytesValue(
                    new byte[]{1, 2, 3}, aggregateLimit), aggregateLimit), "limit_exceeded");
            expectCategory(() -> new Payloads.BytesValue(null, limits), "invalid_argument");
            expectCategory(() -> new Payloads.ProgramChunk(1, 0, null, limits), "invalid_argument");
            return Verdict.PASS;
        });

        suite.add("limits/aggregate-public-output-budget-is-exact", ctx -> {
            Limits helloExact = new Limits(8, 1, 0);
            Payloads.Hello hello = new Payloads.Hello(1, 1, "x", 0);
            expect(PayloadCodec.encodeHello(hello, helloExact).length).toBe(8);
            expectCategory(() -> PayloadCodec.encodeHello(hello, new Limits(7, 1, 0)), "limit_exceeded");

            Limits ackExact = new Limits(15, 1, 0);
            Payloads.HelloAck ack = new Payloads.HelloAck(1, "a", "b", 0, 0, 0);
            expect(PayloadCodec.encodeHelloAck(ack, ackExact).length).toBe(15);
            expectCategory(() -> PayloadCodec.encodeHelloAck(ack, new Limits(14, 1, 0)), "limit_exceeded");

            Limits capsExact = new Limits(12, 1, 0);
            Payloads.CapsReportHeader caps = new Payloads.CapsReportHeader("a", "b", 0,
                    0, 0, false, 0, 0);
            expect(PayloadCodec.encodeCapsReportHeader(caps, capsExact).length).toBe(12);
            expectCategory(() -> PayloadCodec.encodeCapsReportHeader(caps, new Limits(11, 1, 0)),
                    "limit_exceeded");

            return Verdict.PASS;
        });

        suite.add("control/source-copy-aggregate-preflight-ordering", ctx -> {
            PreflightOrderingControl.run();
            return Verdict.PASS;
        });

        suite.add("control/named-production-semantic-mutants", ctx -> {
            SemanticMutationControl.run();
            return Verdict.PASS;
        });

        suite.add("limits/slice-primitive-and-frame-boundaries", ctx -> {
            Limits limits = new Limits(4, 2, 3);
            expect(limits.maxPayloadBytes()).toBe(4);
            expect(limits.maxStringBytes()).toBe(2);
            expect(limits.maxCollectionElements()).toBe(3);
            expectCategory(() -> new ByteReader(new byte[0], 0, 0, null), "invalid_argument");
            expectCategory(() -> new ByteReader(new byte[5], 0, 5, limits), "limit_exceeded");
            expectCategory(() -> new ByteReader(new byte[1], 0, 1, limits).readBytes(-1), "limit_exceeded");
            expectCategory(() -> new ByteReader(new byte[]{5}, 0, 1, limits).readByteArray(), "limit_exceeded");
            expectCategory(() -> new ByteReader(new byte[]{5}, 0, 1, limits).readString(), "limit_exceeded");
            expectCategory(() -> new Payloads.ProgramChunk(1, 0, new byte[0], null), "invalid_argument");
            expectCategory(() -> new Payloads.BytesValue(new byte[0], null), "invalid_argument");
            expectCategory(() -> Cobs.encode(new byte[0], 0, 0, null), "invalid_argument");
            expectCategory(() -> Cobs.decode(new byte[15], 0, 15, new Limits(0, 0, 0)), "limit_exceeded");
            expectCategory(() -> Crc16.compute((byte[]) null), "invalid_argument");
            expectCategory(() -> FrameCodec.encodeRawFrame(null, limits), "invalid_argument");
            expectCategory(() -> FrameCodec.encodeRawFrame(new Frame(1, 0, 128, 1, new byte[4],
                    Limits.defaults()), new Limits(3, 2, 3)), "limit_exceeded");
            expectCategory(() -> FrameCodec.decodeFrame(new byte[]{0}, 0, 1, limits), "invalid_cobs");
            expectCategory(() -> FrameCodec.decodeFrame(new byte[]{0}, 0, 1, null), "invalid_argument");
            expectCategory(() -> FrameCodec.decodeRawFrame(new byte[0], 0, 0, null), "invalid_argument");
            expectCategory(() -> FrameCodec.decodeRawFrame(new byte[0], 0, 0, limits), "input_too_short");

            byte[] tooLargePayload = hex("01 00 80 01 00 05 00 00");
            int crc = Crc16.compute(tooLargePayload, 0, tooLargePayload.length - 2);
            tooLargePayload[tooLargePayload.length - 2] = (byte) crc;
            tooLargePayload[tooLargePayload.length - 1] = (byte) (crc >>> 8);
            expectCategory(() -> FrameCodec.decodeRawFrame(tooLargePayload, 0, tooLargePayload.length, limits),
                    "limit_exceeded");

            ProtocolException diagnostic = new ProtocolException(ProtocolException.Code.BAD_CRC, 12, 0x1234);
            expect(diagnostic.code()).toBe(ProtocolException.Code.BAD_CRC);
            expect(diagnostic.offset()).toBe(12);
            expect(diagnostic.detail()).toBe(0x1234L);
            return Verdict.PASS;
        });

        suite.add("limits/writer-range-and-variable-size-guards", ctx -> {
            ByteWriter writer = new ByteWriter(Limits.defaults());
            expect(writer.size()).toBe(0);
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeU8(256), "out_of_range");
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeU16(65536), "out_of_range");
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeU32(-1), "out_of_range");
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeI16(32768), "out_of_range");
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeBytes(null), "invalid_argument");
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeByteArray(null), "invalid_argument");
            expectCategory(() -> new ByteWriter(new Limits(2, 2, 0)).writeByteArray(new byte[3]),
                    "limit_exceeded");
            expectCategory(() -> new ByteWriter(Limits.defaults()).writeString(null), "invalid_argument");
            ByteWriter sizedWriter = new ByteWriter(Limits.defaults());
            sizedWriter.writeByteArray(new byte[128]);
            byte[] sized = sizedWriter.toByteArray();
            expect(sized.length).toBe(130);
            expectCategory(() -> PayloadCodec.encodeHello(new Payloads.Hello(1, 1, "x", 0),
                    new Limits(4, 4, 4)), "limit_exceeded");
            expectCategory(() -> Uleb128.decodeU32(hex("FF FF FF FF 8F"), 0, 5), "uleb_overflow");
            return Verdict.PASS;
        });
    }

    private static int referenceCrc16(byte[] bytes) {
        int crc = 0xFFFF;
        for (byte value : bytes) {
            crc ^= Byte.toUnsignedInt(value) << 8;
            for (int bit = 0; bit < 8; bit++) {
                crc = (crc & 0x8000) == 0 ? crc << 1 : (crc << 1) ^ 0x1021;
                crc &= 0xFFFF;
            }
        }
        return crc;
    }

    private static byte[] slice(byte[] payload) {
        byte[] result = new byte[payload.length + 2];
        result[0] = 0x55;
        System.arraycopy(payload, 0, result, 1, payload.length);
        result[result.length - 1] = 0x66;
        return result;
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
