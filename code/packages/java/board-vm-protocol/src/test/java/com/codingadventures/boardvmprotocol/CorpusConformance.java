package com.codingadventures.boardvmprotocol;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Consumer for the committed language-neutral BVM09 v1 fixture. */
final class CorpusConformance {
    private static final Limits LIMITS = Limits.defaults();
    private static final Path FIXTURE = Path.of("../../../fixtures/board-vm/protocol/v1/frames.tsv");

    private CorpusConformance() {}

    static int register(Suite suite) {
        List<Row> rows = readRows();
        suite.add("corpus/fixture-has-unique-stable-rows", ctx -> {
            Set<String> ids = new HashSet<>();
            for (Row row : rows) {
                if (!ids.add(row.id())) {
                    throw new AssertionError("duplicate corpus id");
                }
            }
            expect(rows.size()).toBe(150);
            return Verdict.PASS;
        });
        for (Row row : rows) {
            suite.add("corpus/" + row.id(), ctx -> checkRow(row));
        }
        return rows.size();
    }

    private static Verdict checkRow(Row row) {
        if (row.expected().startsWith("error=")) {
            ProtocolException thrown = null;
            try {
                decodeInput(row);
            } catch (ProtocolException error) {
                thrown = error;
            }
            expect(thrown == null ? null : thrown.category()).toBe(row.expected().substring(6));
            return Verdict.PASS;
        }
        execute(row);
        return Verdict.PASS;
    }

    /** Run the operation against its input for rejection rows, without parsing error text as data. */
    private static void decodeInput(Row row) {
        byte[] input = row.input();
        switch (row.operation()) {
            case "crc16" -> Crc16.compute(input);
            case "raw" -> FrameCodec.decodeRawFrame(input, 0, input.length, LIMITS);
            case "frame" -> FrameCodec.decodeFrame(input, 0, input.length, LIMITS);
            case "hello" -> PayloadCodec.decodeHello(decodeFramePayload(input), LIMITS);
            case "ping" -> PayloadCodec.decodePing(decodeFramePayload(input), LIMITS);
            case "hello_ack" -> PayloadCodec.decodeHelloAck(input, LIMITS);
            case "capability" -> PayloadCodec.decodeCapability(input, LIMITS);
            case "caps_header" -> PayloadCodec.decodeCapsReportHeader(input, LIMITS);
            case "program_begin" -> PayloadCodec.decodeProgramBegin(input, LIMITS);
            case "program_chunk" -> PayloadCodec.decodeProgramChunk(input, LIMITS);
            case "program_end" -> PayloadCodec.decodeProgramEnd(input, LIMITS);
            case "run_request" -> PayloadCodec.decodeRunRequest(input, LIMITS);
            case "run_report_header" -> PayloadCodec.decodeRunReportHeader(input, LIMITS);
            case "store_program" -> PayloadCodec.decodeStoreProgram(input, LIMITS);
            case "error" -> PayloadCodec.decodeError(input, LIMITS);
            case "pong" -> PayloadCodec.decodePong(input, LIMITS);
            case "value" -> PayloadCodec.decodeValue(input, LIMITS);
            default -> throw new AssertionError("unrecognized fixture operation");
        }
    }

    private static byte[] decodeFramePayload(byte[] input) {
        return FrameCodec.decodeFrame(input, 0, input.length, LIMITS).payload();
    }

    private static void execute(Row row) {
        String expected = row.expected();
        String canonical = null;
        int separator = expected.indexOf(";canonical=");
        if (separator >= 0) {
            canonical = expected.substring(separator + ";canonical=".length());
            expected = expected.substring(0, separator);
        }
        String[] values = semantic(expected);
        switch (row.operation()) {
            case "crc16" -> {
                int actual = Crc16.compute(row.input());
                expect(String.format("crc16=%04x", actual)).toBe(expected);
            }
            case "raw" -> checkRaw(row, values, canonical);
            case "frame" -> checkFrame(row, values);
            case "hello" -> checkHello(row, values);
            case "ping" -> checkPing(row, values);
            case "hello_ack" -> checkHelloAck(row, values);
            case "capability" -> checkCapability(row, values);
            case "caps_header" -> checkCapsHeader(row, values);
            case "program_begin" -> checkProgramBegin(row, values);
            case "program_chunk" -> checkProgramChunk(row, values);
            case "program_end" -> checkProgramEnd(row, values);
            case "run_request" -> checkRunRequest(row, values);
            case "run_report_header" -> checkRunHeader(row, values);
            case "store_program" -> checkStoreProgram(row, values);
            case "error" -> checkError(row, values);
            case "pong" -> checkPong(row, values);
            case "value" -> checkValue(row, values);
            default -> throw new AssertionError("unrecognized fixture operation");
        }
    }

    private static void checkRaw(Row row, String[] fields, String canonical) {
        Frame actual = FrameCodec.decodeRawFrame(row.input(), 0, row.input().length, LIMITS);
        Frame expected = frameFrom(fields, 0, fromHex(fields[4]));
        expect(actual.version()).toBe(expected.version());
        expect(actual.flags()).toBe(expected.flags());
        expect(actual.messageType()).toBe(expected.messageType());
        expect(actual.requestId()).toBe(expected.requestId());
        expect(equal(actual.payload(), expected.payload())).toBeTrue();
        byte[] expectedCanonical = canonical == null ? row.input() : fromHex(canonical);
        expect(equal(FrameCodec.encodeRawFrame(expected, LIMITS), expectedCanonical)).toBeTrue();
    }

    private static void checkFrame(Row row, String[] fields) {
        Frame actual = FrameCodec.decodeFrame(row.input(), 0, row.input().length, LIMITS);
        Frame expected = frameFrom(fields, 0, fromHex(fields[4]));
        compareFrames(actual, expected);
        expect(equal(FrameCodec.encodeFrame(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkHello(Row row, String[] fields) {
        Frame actualFrame = FrameCodec.decodeFrame(row.input(), 0, row.input().length, LIMITS);
        Frame expectedFrame = frameFrom(fields, 0,
                PayloadCodec.encodeHello(new Payloads.Hello(integer(fields[5]), integer(fields[6]),
                        utf8(fromHex(fields[7])), unsigned(fields[8])), LIMITS));
        compareFrames(actualFrame, expectedFrame);
        Payloads.Hello actual = PayloadCodec.decodeHello(actualFrame.payload(), LIMITS);
        Payloads.Hello expected = new Payloads.Hello(integer(fields[5]), integer(fields[6]),
                utf8(fromHex(fields[7])), unsigned(fields[8]));
        expect(actual).toBe(expected);
        expect(equal(FrameCodec.encodeFrame(expectedFrame, LIMITS), row.input())).toBeTrue();
    }

    private static void checkPing(Row row, String[] fields) {
        Frame actualFrame = FrameCodec.decodeFrame(row.input(), 0, row.input().length, LIMITS);
        Frame expectedFrame = frameFrom(fields, 0,
                PayloadCodec.encodePing(new Payloads.Nonce(unsigned(fields[5])), LIMITS));
        compareFrames(actualFrame, expectedFrame);
        expect(PayloadCodec.decodePing(actualFrame.payload(), LIMITS).value()).toBe(unsigned(fields[5]));
        expect(equal(FrameCodec.encodeFrame(expectedFrame, LIMITS), row.input())).toBeTrue();
    }

    private static void checkHelloAck(Row row, String[] fields) {
        Payloads.HelloAck actual = PayloadCodec.decodeHelloAck(row.input(), LIMITS);
        Payloads.HelloAck expected = new Payloads.HelloAck(integer(fields[0]), utf8(fromHex(fields[1])),
                utf8(fromHex(fields[2])), unsigned(fields[3]), unsigned(fields[4]), integer(fields[5]));
        expect(actual).toBe(expected);
        expect(equal(PayloadCodec.encodeHelloAck(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkCapability(Row row, String[] fields) {
        Payloads.CapabilityDescriptor actual = PayloadCodec.decodeCapability(row.input(), LIMITS);
        Payloads.CapabilityDescriptor expected = new Payloads.CapabilityDescriptor(integer(fields[0]),
                integer(fields[1]), integer(fields[2]), utf8(fromHex(fields[3])));
        expect(actual).toBe(expected);
        expect(equal(PayloadCodec.encodeCapability(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkCapsHeader(Row row, String[] fields) {
        Payloads.CapsReportHeader actual = PayloadCodec.decodeCapsReportHeader(row.input(), LIMITS);
        Payloads.CapsReportHeader expected = new Payloads.CapsReportHeader(utf8(fromHex(fields[0])),
                utf8(fromHex(fields[1])), unsigned(fields[2]), integer(fields[3]), integer(fields[4]),
                integer(fields[5]) == 1, unsigned(fields[6]), row.input().length);
        expect(actual).toBe(expected);
        expect(equal(PayloadCodec.encodeCapsReportHeader(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkProgramBegin(Row row, String[] fields) {
        Payloads.ProgramBegin expected = new Payloads.ProgramBegin(integer(fields[0]), integer(fields[1]),
                unsigned(fields[2]), unsigned(fields[3]));
        expect(PayloadCodec.decodeProgramBegin(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeProgramBegin(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkProgramChunk(Row row, String[] fields) {
        Payloads.ProgramChunk expected = new Payloads.ProgramChunk(integer(fields[0]), unsigned(fields[1]),
                fromHex(fields[2]), LIMITS);
        expect(PayloadCodec.decodeProgramChunk(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeProgramChunk(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkProgramEnd(Row row, String[] fields) {
        Payloads.ProgramEnd expected = new Payloads.ProgramEnd(integer(fields[0]));
        expect(PayloadCodec.decodeProgramEnd(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeProgramEnd(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkRunRequest(Row row, String[] fields) {
        Payloads.RunRequest expected = new Payloads.RunRequest(integer(fields[0]), integer(fields[1]),
                unsigned(fields[2]), unsigned(fields[3]));
        expect(PayloadCodec.decodeRunRequest(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeRunRequest(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkRunHeader(Row row, String[] fields) {
        Payloads.RunReportHeader expected = new Payloads.RunReportHeader(integer(fields[0]), integer(fields[1]),
                unsigned(fields[2]), unsigned(fields[3]), integer(fields[4]), integer(fields[5]),
                unsigned(fields[6]), row.input().length);
        expect(PayloadCodec.decodeRunReportHeader(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeRunReportHeader(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkStoreProgram(Row row, String[] fields) {
        Payloads.StoreProgram expected = new Payloads.StoreProgram(integer(fields[0]), integer(fields[1]),
                integer(fields[2]));
        expect(PayloadCodec.decodeStoreProgram(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeStoreProgram(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkError(Row row, String[] fields) {
        Payloads.ErrorPayload expected = new Payloads.ErrorPayload(integer(fields[0]), integer(fields[1]),
                integer(fields[2]), unsigned(fields[3]), utf8(fromHex(fields[4])));
        expect(PayloadCodec.decodeError(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeError(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkPong(Row row, String[] fields) {
        Payloads.Nonce expected = new Payloads.Nonce(unsigned(fields[0]));
        expect(PayloadCodec.decodePong(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodePong(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void checkValue(Row row, String[] fields) {
        Payloads.Value expected = switch (fields[0]) {
            case "unit" -> new Payloads.UnitValue();
            case "bool" -> new Payloads.BoolValue(integer(fields[1]) == 1);
            case "u8" -> new Payloads.U8Value(integer(fields[1]));
            case "u16" -> new Payloads.U16Value(integer(fields[1]));
            case "u32" -> new Payloads.U32Value(unsigned(fields[1]));
            case "i16" -> new Payloads.I16Value((short) Integer.parseInt(fields[1]));
            case "handle" -> new Payloads.HandleValue(integer(fields[1]));
            case "bytes" -> new Payloads.BytesValue(fromHex(fields[1]), LIMITS);
            case "string" -> new Payloads.StringValue(utf8(fromHex(fields[1])));
            default -> throw new AssertionError("unknown value kind");
        };
        expect(PayloadCodec.decodeValue(row.input(), LIMITS)).toBe(expected);
        expect(equal(PayloadCodec.encodeValue(expected, LIMITS), row.input())).toBeTrue();
    }

    private static void compareFrames(Frame actual, Frame expected) {
        expect(actual.version()).toBe(expected.version());
        expect(actual.flags()).toBe(expected.flags());
        expect(actual.messageType()).toBe(expected.messageType());
        expect(actual.requestId()).toBe(expected.requestId());
        expect(equal(actual.payload(), expected.payload())).toBeTrue();
    }

    private static Frame frameFrom(String[] fields, int start, byte[] payload) {
        return new Frame(version(fields[start]), integer(fields[start + 1]), integer(fields[start + 2]),
                integer(fields[start + 3]), payload, LIMITS);
    }

    private static String[] semantic(String expected) {
        int equals = expected.indexOf('=');
        if (equals < 1) {
            throw new AssertionError("bad corpus semantic row");
        }
        return expected.substring(equals + 1).split(",", -1);
    }

    private static List<Row> readRows() {
        try {
            List<String> lines = Files.readAllLines(FIXTURE, StandardCharsets.UTF_8);
            if (lines.size() < 2 || !lines.get(0).equals("# bvm-protocol-corpus-v1")
                    || !lines.get(1).equals("id\toperation\tinput_hex\texpected")) {
                throw new AssertionError("unexpected corpus header");
            }
            List<Row> rows = new ArrayList<>();
            Set<String> ids = new HashSet<>();
            for (int i = 2; i < lines.size(); i++) {
                String line = lines.get(i);
                if (line.isEmpty() || line.startsWith("#")) {
                    continue;
                }
                String[] fields = line.split("\t", -1);
                if (fields.length != 4 || !ids.add(fields[0])) {
                    throw new AssertionError("invalid or repeated corpus row");
                }
                rows.add(new Row(fields[0], fields[1], fromHex(fields[2]), fields[3]));
            }
            return List.copyOf(rows);
        } catch (IOException error) {
            throw new AssertionError("could not read shared BVM09 corpus");
        }
    }

    private static byte[] fromHex(String hex) {
        if (hex.equals("-")) {
            return new byte[0];
        }
        if ((hex.length() & 1) != 0) {
            throw new AssertionError("odd corpus hex");
        }
        byte[] bytes = new byte[hex.length() / 2];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) Integer.parseInt(hex.substring(i * 2, i * 2 + 2), 16);
        }
        return bytes;
    }

    private static String utf8(byte[] bytes) {
        try {
            return StandardCharsets.UTF_8.newDecoder().decode(java.nio.ByteBuffer.wrap(bytes)).toString();
        } catch (java.nio.charset.CharacterCodingException error) {
            throw new AssertionError("fixture semantic contains invalid UTF-8");
        }
    }

    private static int version(String value) {
        if (value.length() < 2 || value.charAt(0) != 'v') {
            throw new AssertionError("missing corpus version marker");
        }
        return Integer.parseInt(value.substring(1));
    }

    private static int integer(String value) {
        return Integer.parseInt(value);
    }

    private static long unsigned(String value) {
        return Long.parseUnsignedLong(value);
    }

    private static boolean equal(byte[] left, byte[] right) {
        return java.util.Arrays.equals(left, right);
    }

    private record Row(String id, String operation, byte[] input, String expected) {
        private Row {
            input = java.util.Arrays.copyOf(input, input.length);
        }

        @Override
        public byte[] input() {
            return java.util.Arrays.copyOf(input, input.length);
        }
    }
}
