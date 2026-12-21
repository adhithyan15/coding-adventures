using System.Globalization;
using System.Text;
using CodingAdventures.TestBootstrap.L0;

namespace CodingAdventures.BoardVmProtocol.Tests;

public static class Program
{
    public static int Main(string[] args)
    {
        var injectFailure = args.Contains("--inject-failure", StringComparer.Ordinal);
        var cleanArgs = args.Where(arg => arg != "--inject-failure").ToArray();
        return RunMain.Run(BuildSuite(injectFailure), cleanArgs);
    }

    public static Suite BuildSuite(bool injectFailure = false)
    {
        var suite = new Suite();
        Register(suite, "bvm09-live-corpus", () => CorpusCases(injectFailure));
        Register(suite, "crc-and-uleb-bounded-oracles", PrimitiveOracles);
        Register(suite, "cobs-terminal-full-block-boundaries", CobsBoundaryCases);
        Register(suite, "frame-slices-version-flags-and-crc-order", FrameCases);
        Register(suite, "strict-unicode-and-payload-bounds", UnicodeAndBounds);
        Register(suite, "header-count-does-not-consume-body", HeaderCountCases);
        Register(suite, "public-values-defensively-own-arrays", OwnershipCases);
        Register(suite, "typed-null-and-invalid-range-refusals", TypedRefusals);
        Register(suite, "injected-failure-witness", () =>
        {
            if (injectFailure) throw new InvalidOperationException("injected-failure-witness");
        });
        return suite;
    }

    public static (int ExitCode, string Stdout, string Stderr) RunSuite(Suite suite)
    {
        using var stdout = new StringWriter(CultureInfo.InvariantCulture);
        using var stderr = new StringWriter(CultureInfo.InvariantCulture);
        var code = RunMain.Run(suite, Array.Empty<string>(), stdout, stderr);
        return (code, stdout.ToString(), stderr.ToString());
    }

    private static void Register(Suite suite, string name, Action body) => suite.Add(name, _ =>
    {
        try { body(); return Verdict.Pass; }
        catch (Exception error) { return Verdict.Fail(L0FailureIds.Panic, error.Message); }
    });

    private static void Check(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException(message);
    }

    private static void Same<T>(T actual, T expected, string label) where T : notnull =>
        Check(EqualityComparer<T>.Default.Equals(actual, expected), $"{label}: got {actual}, expected {expected}");

    private static void Bytes(byte[] actual, byte[] expected, string label) =>
        Check(actual.AsSpan().SequenceEqual(expected), $"{label}: byte sequence mismatch");

    private static void ExpectError(Action action, string category, string label)
    {
        try { action(); }
        catch (ProtocolException error)
        {
            Same(error.Category, category, label);
            return;
        }
        throw new InvalidOperationException($"{label}: expected {category}");
    }

    private static void ExpectErrorAt(Action action, string category, int offset, string label)
    {
        try { action(); }
        catch (ProtocolException error)
        {
            Same(error.Category, category, label);
            Same(error.Offset, offset, label + " offset");
            return;
        }
        throw new InvalidOperationException($"{label}: expected {category}");
    }

    private static string[][] ReadCorpusRows()
    {
        var path = Path.Combine(FindRepoRoot(), "code", "fixtures", "board-vm", "protocol", "v1", "frames.tsv");
        var rows = File.ReadAllLines(path, Encoding.UTF8).Where(line => line.Length > 0 && line[0] != '#').ToArray();
        Same(rows[0], "id\toperation\tinput_hex\texpected", "fixture header");
        return rows.Skip(1).Select(line => line.Split('\t')).ToArray();
    }

    private static void CorpusCases(bool injectFailure)
    {
        var data = ReadCorpusRows();
        Same(data.Length, 150, "fixture row count");
        Same(data.Select(row => row[0]).Distinct(StringComparer.Ordinal).Count(), data.Length, "unique corpus ids");
        Same(data.Select(row => row[1]).Distinct(StringComparer.Ordinal).Count(), 17, "operation count");
        Same(data.Count(row => !row[3].StartsWith("error=", StringComparison.Ordinal)), 34, "accepted row count");
        Same(data.Count(row => row[3].StartsWith("error=", StringComparison.Ordinal)), 116, "rejected row count");

        foreach (var row in data)
        {
            var input = ParseHex(row[2]);
            var expected = row[3];
            if (expected.StartsWith("error=", StringComparison.Ordinal))
            {
                var category = expected[6..];
                ExpectError(() => DecodeOnlyRow(row[1], input), category, row[0]);
                continue;
            }

            var actual = DecodeRow(row[1], input);
            var canonical = expected.IndexOf(";canonical=", StringComparison.Ordinal);
            var semantic = canonical < 0 ? expected : expected[..canonical];
            Same(actual, semantic, row[0]);
            var encodedExpected = EncodeExpectedRow(row[1], semantic);
            if (encodedExpected is not null)
            {
                var canonicalBytes = canonical < 0 ? input : ParseHex(expected[(canonical + ";canonical=".Length)..]);
                Bytes(encodedExpected, canonicalBytes, row[0] + " canonical encoding from TSV tuple");
            }
        }

        if (injectFailure)
            throw new InvalidOperationException("injected-failure-witness");
    }

    private static string DecodeRow(string operation, byte[] input)
    {
        var limits = new ProtocolLimits();
        switch (operation)
        {
            case "crc16":
                return $"crc16={BoardVmCodec.Crc16(input):x4}";
            case "raw":
            {
                var frame = BoardVmCodec.DecodeRawFrame(input, 0, input.Length, limits).Value;
                return FrameText("raw", frame);
            }
            case "frame":
            {
                var frame = BoardVmCodec.DecodeFrame(input, 0, input.Length, limits).Value;
                return FrameText("frame", frame);
            }
            case "hello":
            {
                var frame = BoardVmCodec.DecodeFrame(input, 0, input.Length, limits).Value;
                var p = PayloadCodec.DecodeHello(frame.Payload, 0, frame.Payload.Length, limits);
                var semantic = $"hello={FrameFields(frame)},{p.MinVersion},{p.MaxVersion},{HexText(Encoding.UTF8.GetBytes(p.HostName))},{p.HostNonce}";
                return semantic;
            }
            case "ping":
            {
                var frame = BoardVmCodec.DecodeFrame(input, 0, input.Length, limits).Value;
                var p = PayloadCodec.DecodePing(frame.Payload, 0, frame.Payload.Length, limits);
                return $"ping={FrameFields(frame)},{p.Nonce}";
            }
            case "hello_ack":
            {
                var p = PayloadCodec.DecodeHelloAck(input, 0, input.Length, limits);
                return $"hello_ack={p.SelectedVersion},{Utf8Hex(p.BoardName)},{Utf8Hex(p.RuntimeName)},{p.HostNonce},{p.BoardNonce},{p.MaxFramePayload}";
            }
            case "capability":
            {
                var p = PayloadCodec.DecodeCapability(input, 0, input.Length, limits);
                return $"capability={p.Id},{p.Version},{p.Flags},{Utf8Hex(p.Name)}";
            }
            case "caps_header":
            {
                var result = PayloadCodec.DecodeCapsHeader(input, 0, input.Length, limits);
                Same(result.BytesConsumed, input.Length, "caps header corpus extent");
                var p = result.Value;
                return $"caps_header={Utf8Hex(p.BoardId)},{Utf8Hex(p.RuntimeId)},{p.MaxProgramBytes},{p.MaxStackValues},{p.MaxHandles},{(p.SupportsStoreProgram ? 1 : 0)},{p.CapabilityCount}";
            }
            case "program_begin":
            {
                var p = PayloadCodec.DecodeProgramBegin(input, 0, input.Length, limits);
                return $"program_begin={p.ProgramId},{p.Format},{p.TotalLength},{p.ProgramCrc32}";
            }
            case "program_chunk":
            {
                var p = PayloadCodec.DecodeProgramChunk(input, 0, input.Length, limits);
                return $"program_chunk={p.ProgramId},{p.Offset},{HexText(p.Bytes)}";
            }
            case "program_end":
            {
                var p = PayloadCodec.DecodeProgramEnd(input, 0, input.Length, limits);
                return $"program_end={p.ProgramId}";
            }
            case "run_request":
            {
                var p = PayloadCodec.DecodeRunRequest(input, 0, input.Length, limits);
                return $"run_request={p.ProgramId},{p.Flags},{p.InstructionBudget},{p.TimeBudgetMs}";
            }
            case "run_report_header":
            {
                var result = PayloadCodec.DecodeRunReportHeader(input, 0, input.Length, limits);
                Same(result.BytesConsumed, input.Length, "run header corpus extent");
                var p = result.Value;
                return $"run_report_header={p.ProgramId},{p.Status},{p.InstructionsExecuted},{p.ElapsedMs},{p.StackDepth},{p.OpenHandles},{p.ReturnCount}";
            }
            case "store_program":
            {
                var p = PayloadCodec.DecodeStoreProgram(input, 0, input.Length, limits);
                return $"store_program={p.ProgramId},{p.Slot},{p.BootPolicy}";
            }
            case "error":
            {
                var p = PayloadCodec.DecodeError(input, 0, input.Length, limits);
                return $"error_payload={p.Code},{p.RequestId},{p.ProgramId},{p.BytecodeOffset},{Utf8Hex(p.Message)}";
            }
            case "pong":
            {
                var p = PayloadCodec.DecodePong(input, 0, input.Length, limits);
                return $"pong={p.Nonce}";
            }
            case "value":
            {
                var p = PayloadCodec.DecodeValue(input, 0, input.Length, limits);
                return "value=" + ValueText(p);
            }
            default:
                throw new InvalidOperationException("unhandled fixture operation: " + operation);
        }
    }

    // Corpus encoders are constructed from the independently checked TSV
    // semantic columns, never from the decoder result above. In particular,
    // typed payload encoders get models parsed from expected values and HELLO
    // / PING frames are rebuilt around those encoded payloads.
    private static byte[]? EncodeExpectedRow(string operation, string expected)
    {
        var value = expected[(expected.IndexOf('=') + 1)..];
        var fields = value.Split(',');
        var limits = new ProtocolLimits();
        switch (operation)
        {
            case "crc16": return null;
            case "raw": return BoardVmCodec.EncodeRawFrame(ExpectedFrame(fields), limits);
            case "frame": return BoardVmCodec.EncodeFrame(ExpectedFrame(fields), limits);
            case "hello":
            {
                var payload = PayloadCodec.EncodeHello(new HelloPayload(
                    Byte(fields[5]), Byte(fields[6]), Utf8(fields[7]), UInt32(fields[8])), limits);
                return BoardVmCodec.EncodeFrame(ExpectedFrame(fields, payload), limits);
            }
            case "ping":
            {
                var payload = PayloadCodec.EncodePing(new PingPayload(UInt32(fields[5])), limits);
                return BoardVmCodec.EncodeFrame(ExpectedFrame(fields, payload), limits);
            }
            case "hello_ack":
                return PayloadCodec.EncodeHelloAck(new HelloAckPayload(
                    Byte(fields[0]), Utf8(fields[1]), Utf8(fields[2]), UInt32(fields[3]),
                    UInt32(fields[4]), UInt16(fields[5])), limits);
            case "capability":
                return PayloadCodec.EncodeCapability(new CapabilityDescriptor(
                    UInt16(fields[0]), Byte(fields[1]), UInt16(fields[2]), Utf8(fields[3])), limits);
            case "caps_header":
                return PayloadCodec.EncodeCapsHeader(new CapsReportHeader(
                    Utf8(fields[0]), Utf8(fields[1]), UInt32(fields[2]), Byte(fields[3]),
                    Byte(fields[4]), fields[5] == "1", UInt32(fields[6])), limits);
            case "program_begin":
                return PayloadCodec.EncodeProgramBegin(new ProgramBeginPayload(
                    UInt16(fields[0]), Byte(fields[1]), UInt32(fields[2]), UInt32(fields[3])), limits);
            case "program_chunk":
                return PayloadCodec.EncodeProgramChunk(new ProgramChunkPayload(
                    UInt16(fields[0]), UInt32(fields[1]), ParseHex(fields[2]), limits), limits);
            case "program_end":
                return PayloadCodec.EncodeProgramEnd(new ProgramEndPayload(UInt16(fields[0])), limits);
            case "run_request":
                return PayloadCodec.EncodeRunRequest(new RunRequestPayload(
                    UInt16(fields[0]), Byte(fields[1]), UInt32(fields[2]), UInt32(fields[3])), limits);
            case "run_report_header":
                return PayloadCodec.EncodeRunReportHeader(new RunReportHeader(
                    UInt16(fields[0]), Byte(fields[1]), UInt32(fields[2]), UInt32(fields[3]),
                    Byte(fields[4]), Byte(fields[5]), UInt32(fields[6])), limits);
            case "store_program":
                return PayloadCodec.EncodeStoreProgram(new StoreProgramPayload(
                    UInt16(fields[0]), Byte(fields[1]), Byte(fields[2])), limits);
            case "error":
                return PayloadCodec.EncodeError(new ErrorPayload(
                    UInt16(fields[0]), UInt16(fields[1]), UInt16(fields[2]), UInt32(fields[3]), Utf8(fields[4])), limits);
            case "pong":
                return PayloadCodec.EncodePong(new PongPayload(UInt32(fields[0])), limits);
            case "value":
                return PayloadCodec.EncodeValue(ExpectedValue(value), limits);
            default: throw new InvalidOperationException("unhandled expected encoder operation: " + operation);
        }
    }

    private static BoardFrame ExpectedFrame(string[] fields, byte[]? encodedPayload = null)
    {
        var payload = encodedPayload ?? ParseHex(fields[4]);
        return new BoardFrame(Byte(fields[0][1..]), Byte(fields[1]), Byte(fields[2]), UInt16(fields[3]), payload);
    }

    private static BoardValue ExpectedValue(string value)
    {
        if (value == "unit") return BoardValue.Unit();
        var fields = value.Split(',');
        return fields[0] switch
        {
            "bool" => BoardValue.Bool(fields[1] == "1"),
            "u8" => BoardValue.U8(Byte(fields[1])),
            "u16" => BoardValue.U16(UInt16(fields[1])),
            "u32" => BoardValue.U32(UInt32(fields[1])),
            "i16" => BoardValue.I16(short.Parse(fields[1], NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture)),
            "handle" => BoardValue.Handle(UInt16(fields[1])),
            "bytes" => BoardValue.ByteArray(ParseHex(fields[1])),
            "string" => BoardValue.String(Utf8(fields[1])),
            _ => throw new InvalidOperationException("unhandled expected value tuple: " + fields[0])
        };
    }

    private static string Utf8(string hex) => new UTF8Encoding(false, true).GetString(ParseHex(hex));
    private static byte Byte(string value) => byte.Parse(value, NumberStyles.None, CultureInfo.InvariantCulture);
    private static ushort UInt16(string value) => ushort.Parse(value, NumberStyles.None, CultureInfo.InvariantCulture);
    private static uint UInt32(string value) => uint.Parse(value, NumberStyles.None, CultureInfo.InvariantCulture);

    private static string FrameText(string op, BoardFrame f) => $"{op}={FrameFields(f)}";
    private static string FrameFields(BoardFrame f) => $"v{f.Version},{f.Flags},{f.MessageType},{f.RequestId},{HexText(f.Payload)}";
    private static string ValueText(BoardValue value) => value.Kind switch
    {
        ValueKind.Unit => "unit",
        ValueKind.Bool => "bool," + (value.Boolean ? "1" : "0"),
        ValueKind.U8 => "u8," + value.Number,
        ValueKind.U16 => "u16," + value.Number,
        ValueKind.U32 => "u32," + value.Number,
        ValueKind.I16 => "i16," + value.Signed,
        ValueKind.Handle => "handle," + value.Number,
        ValueKind.Bytes => "bytes," + HexText(value.Bytes),
        ValueKind.String => "string," + Utf8Hex(value.Text!),
        _ => throw new InvalidOperationException("unknown value kind")
    };

    private static byte[] ParseHex(string text)
    {
        if (text == "-") return [];
        return Convert.FromHexString(text);
    }

    private static string HexText(byte[] bytes) => bytes.Length == 0 ? "-" : Convert.ToHexString(bytes).ToLowerInvariant();
    private static string Utf8Hex(string text) => HexText(Encoding.UTF8.GetBytes(text));

    private static string FindRepoRoot()
    {
        for (var directory = new DirectoryInfo(Directory.GetCurrentDirectory()); directory is not null; directory = directory.Parent)
            if (File.Exists(Path.Combine(directory.FullName, "code", "fixtures", "board-vm", "protocol", "v1", "frames.tsv")))
                return directory.FullName;
        throw new DirectoryNotFoundException("repository fixture root not found from test cwd");
    }

    private static void PrimitiveOracles()
    {
        var check = Encoding.ASCII.GetBytes("123456789");
        Same(BoardVmCodec.Crc16(check), (ushort)0x29b1, "CRC published vector");
        for (var octet = 0; octet < 256; octet++)
        {
            var input = new[] { (byte)octet };
            var expected = System.Buffers.Binary.BinaryPrimitives.ReadUInt16BigEndian(CrcOracle.SingleByte.AsSpan(octet * 2, 2));
            Same(BoardVmCodec.Crc16(input), expected, $"CRC octet {octet}");
        }
        for (var selectedVersion = 0; selectedVersion < 256; selectedVersion++)
        {
            var value = new HelloAckPayload((byte)selectedVersion, "", "", 0, 0, 0);
            var encoded = PayloadCodec.EncodeHelloAck(value);
            var decoded = PayloadCodec.DecodeHelloAck(encoded, 0, encoded.Length);
            Same(decoded.SelectedVersion, (byte)selectedVersion, $"HELLO_ACK selected_version {selectedVersion}");
            Bytes(PayloadCodec.EncodeHelloAck(decoded), encoded, $"HELLO_ACK version round-trip {selectedVersion}");
        }
        for (uint value = 0; value < 300; value++)
        {
            var encoded = BoardVmCodec.EncodeUleb(value);
            var source = new byte[encoded.Length + 2];
            encoded.CopyTo(source, 1);
            var decoded = BoardVmCodec.DecodeUleb(source, 1, encoded.Length);
            Same(decoded.Value, value, $"ULEB {value}");
            Same(decoded.BytesConsumed, encoded.Length, $"ULEB width {value}");
        }
        var nonminimal = new byte[] { 0x80, 0x00 };
        Same(BoardVmCodec.DecodeUleb(nonminimal, 0, nonminimal.Length).Value, 0U, "bounded nonminimal ULEB");
        var maxFiveByte = new byte[] { 0xff, 0xff, 0xff, 0xff, 0x0f };
        Same(BoardVmCodec.DecodeUleb(maxFiveByte, 0, maxFiveByte.Length).Value, uint.MaxValue, "maximum five-byte ULEB");
        var nonminimalFiveByte = new byte[] { 0x81, 0x80, 0x80, 0x80, 0x00 };
        Same(BoardVmCodec.DecodeUleb(nonminimalFiveByte, 0, nonminimalFiveByte.Length).Value, 1U, "bounded nonminimal five-byte ULEB");
        ExpectError(() => BoardVmCodec.DecodeUleb(new byte[] { 0x80 }, 0, 1), "truncated_uleb", "truncated ULEB");
        ExpectError(() => BoardVmCodec.DecodeUleb(new byte[] { 0xff, 0xff, 0xff, 0xff, 0x10 }, 0, 5), "uleb_overflow", "overflow ULEB");
    }

    private static void DecodeOnlyRow(string operation, byte[] input)
    {
        var limits = new ProtocolLimits();
        switch (operation)
        {
            case "crc16": _ = BoardVmCodec.Crc16(input); break;
            case "raw": _ = BoardVmCodec.DecodeRawFrame(input, 0, input.Length, limits); break;
            case "frame": _ = BoardVmCodec.DecodeFrame(input, 0, input.Length, limits); break;
            case "hello":
            {
                var frame = BoardVmCodec.DecodeFrame(input, 0, input.Length, limits).Value;
                _ = PayloadCodec.DecodeHello(frame.Payload, 0, frame.Payload.Length, limits);
                break;
            }
            case "ping":
            {
                var frame = BoardVmCodec.DecodeFrame(input, 0, input.Length, limits).Value;
                _ = PayloadCodec.DecodePing(frame.Payload, 0, frame.Payload.Length, limits);
                break;
            }
            case "hello_ack": _ = PayloadCodec.DecodeHelloAck(input, 0, input.Length, limits); break;
            case "capability": _ = PayloadCodec.DecodeCapability(input, 0, input.Length, limits); break;
            case "caps_header": _ = PayloadCodec.DecodeCapsHeader(input, 0, input.Length, limits); break;
            case "program_begin": _ = PayloadCodec.DecodeProgramBegin(input, 0, input.Length, limits); break;
            case "program_chunk": _ = PayloadCodec.DecodeProgramChunk(input, 0, input.Length, limits); break;
            case "program_end": _ = PayloadCodec.DecodeProgramEnd(input, 0, input.Length, limits); break;
            case "run_request": _ = PayloadCodec.DecodeRunRequest(input, 0, input.Length, limits); break;
            case "run_report_header": _ = PayloadCodec.DecodeRunReportHeader(input, 0, input.Length, limits); break;
            case "store_program": _ = PayloadCodec.DecodeStoreProgram(input, 0, input.Length, limits); break;
            case "error": _ = PayloadCodec.DecodeError(input, 0, input.Length, limits); break;
            case "pong": _ = PayloadCodec.DecodePong(input, 0, input.Length, limits); break;
            case "value": _ = PayloadCodec.DecodeValue(input, 0, input.Length, limits); break;
            default: throw new InvalidOperationException("unhandled fixture operation: " + operation);
        }
    }

    private static void CobsBoundaryCases()
    {
        ExpectError(() => BoardVmCodec.CobsDecode(ReadOnlySpan<byte>.Empty), "invalid_cobs", "empty COBS block");
        ExpectError(() => BoardVmCodec.CobsDecode(new byte[] { 0 }), "invalid_cobs", "COBS zero code byte");
        var zeroData = new byte[] { 0, 0x41, 0, 0 };
        var zeroEncoded = BoardVmCodec.CobsEncode(zeroData);
        Bytes(zeroEncoded, new byte[] { 1, 2, 0x41, 1, 1 }, "COBS zero-separated independent byte oracle");
        Bytes(BoardVmCodec.CobsDecode(zeroEncoded), zeroData, "COBS zero-separated round trip");
        foreach (var size in new[] { 253, 254, 255, 508 })
        {
            var data = Enumerable.Repeat((byte)0x41, size).ToArray();
            var encoded = BoardVmCodec.CobsEncode(data);
            var expectedLength = size + (size - 1) / 254 + 1;
            Same(encoded.Length, expectedLength, $"COBS size {size}");
            Same(encoded[0], (byte)(size >= 254 ? 0xff : size + 1), $"COBS first code {size}");
            Bytes(encoded, ExpectedNonzeroCobs(size), $"COBS independent byte oracle {size}");
            Bytes(BoardVmCodec.CobsDecode(encoded), data, $"COBS round trip {size}");
        }
        var fullBlock = BoardVmCodec.CobsEncode(Enumerable.Repeat((byte)0x41, 254).ToArray());
        Same(fullBlock.Length, 255, "terminal full COBS block has no extra sentinel");
        Bytes(fullBlock, ExpectedNonzeroCobs(254), "terminal full COBS block exact bytes");
        var outputLimit = new ProtocolLimits(288); // raw cap 300, wire cap 303
        ExpectError(() => BoardVmCodec.CobsDecode(new byte[304], outputLimit), "limit_exceeded", "COBS wire cap before decode allocation");
        var tooMuchRaw = Enumerable.Repeat((byte)0x41, 301).ToArray();
        tooMuchRaw[100] = 0;
        var encodedOverRaw = BoardVmCodec.CobsEncode(tooMuchRaw);
        Same(encodedOverRaw.Length, 302, "COBS within wire cap but expands above raw cap");
        ExpectError(() => BoardVmCodec.CobsDecode(encodedOverRaw, outputLimit), "limit_exceeded", "COBS decoded raw output cap");
        ExpectError(() => BoardVmCodec.CobsDecode(Enumerable.Repeat((byte)1, 302).ToArray(), outputLimit), "limit_exceeded", "COBS inserted-zero output cap");
        ExpectError(() => BoardVmCodec.CobsDecode(new byte[] { 0x03, 0x01, 0x00, 0x02 }), "invalid_cobs", "COBS embedded zero");
        ExpectError(() => BoardVmCodec.CobsDecode(new byte[] { 0x03, 0xaa }), "invalid_cobs", "COBS truncated run");
    }

    private static byte[] ExpectedNonzeroCobs(int size)
    {
        var result = new List<byte>();
        var remaining = size;
        while (remaining >= 254)
        {
            result.Add(0xff);
            result.AddRange(Enumerable.Repeat((byte)0x41, 254));
            remaining -= 254;
        }
        if (remaining > 0)
        {
            result.Add((byte)(remaining + 1));
            result.AddRange(Enumerable.Repeat((byte)0x41, remaining));
        }
        return result.ToArray();
    }

    private static void FrameCases()
    {
        PublicCoverageWitnesses.BoardFrameNullPayload();
        var limits = new ProtocolLimits(3);
        var original = new byte[] { 1, 2, 3, 4 };
        var frame = new BoardFrame(1, 0, 128, 42, new byte[] { 1, 2 }, limits);
        var wire = BoardVmCodec.EncodeFrame(frame, limits);
        var surrounded = new byte[wire.Length + 2];
        wire.CopyTo(surrounded, 1); surrounded[^1] = 0xff;
        var decoded = BoardVmCodec.DecodeFrame(surrounded, 1, wire.Length, limits);
        Same(decoded.BytesConsumed, wire.Length, "frame slice consumed");
        Bytes(decoded.Value.Payload, new byte[] { 1, 2 }, "frame payload slice");
        var payloadSlice = new byte[] { 0xff, 1, 1, 1, (byte)'x', 0, 0, 0, 0, 0xee };
        Same(PayloadCodec.DecodeHello(payloadSlice, 1, 8).HostName, "x", "payload nonzero offset slice");
        ExpectError(() => BoardVmCodec.DecodeFrame(null!, 0, 0, limits), "invalid_argument", "null frame array");
        ExpectError(() => BoardVmCodec.DecodeFrame(original, int.MaxValue, 4, limits), "input_too_short", "overflowing slice extent");
        ExpectError(() => BoardVmCodec.DecodeFrame(original, -1, 2, limits), "invalid_argument", "negative slice offset");
        ExpectError(() => BoardVmCodec.DecodeFrame(Array.Empty<byte>(), 0, 0, limits), "input_too_short", "empty frame");
        ExpectError(() => BoardVmCodec.DecodeFrame(new byte[] { 1 }, 0, 1, limits), "missing_terminator", "missing delimiter");
        ExpectError(() => BoardVmCodec.DecodeFrame(new byte[limits.MaxWireBytes + 1], 0, limits.MaxWireBytes + 1, limits), "limit_exceeded", "wire input cap");
        ExpectError(() => BoardVmCodec.DecodeRawFrame(new byte[limits.MaxRawBytes + 1], 0, limits.MaxRawBytes + 1, limits), "limit_exceeded", "raw input cap");
        ExpectError(() => BoardVmCodec.CobsEncode(new byte[limits.MaxRawBytes + 1], limits), "limit_exceeded", "COBS raw input cap");
        ExpectError(() => BoardVmCodec.EncodeRawFrame(null!), "invalid_argument", "null raw frame encoder value");
        ExpectError(() => BoardVmCodec.EncodeFrame(null!), "invalid_argument", "null wire frame encoder value");
        ExpectError(() => BoardVmCodec.EncodeRawFrame(new BoardFrame(2, 0, 1, 1, [])), "unsupported_version:2", "encoder version range");
        ExpectError(() => BoardVmCodec.EncodeRawFrame(new BoardFrame(1, 8, 1, 1, [])), "reserved_flags:8", "encoder reserved flags");
        var source = new byte[] { 8, 9 };
        var owned = new BoardFrame(1, 0, 128, 1, source, limits);
        source[0] = 0;
        var returned = owned.Payload; returned[1] = 0;
        Bytes(owned.Payload, new byte[] { 8, 9 }, "frame owns bytes");

        var unsupportedVersion = RawWithVersion(2, 0);
        ExpectError(() => BoardVmCodec.DecodeRawFrame(unsupportedVersion, 0, unsupportedVersion.Length), "unsupported_version:2", "unsupported version after CRC");
        var reserved = RawWithVersion(1, 8);
        ExpectError(() => BoardVmCodec.DecodeRawFrame(reserved, 0, reserved.Length), "reserved_flags:8", "reserved flag detail");
        var badCrc = (byte[])BoardVmCodec.EncodeFrame(new BoardFrame(1, 0, 20, 1, new byte[] { 1, 2, 3 })).Clone();
        badCrc[2] ^= 1;
        ExpectError(() => BoardVmCodec.DecodeFrame(badCrc, 0, badCrc.Length), "bad_crc", "CRC precedence");
        var compoundFault = Convert.FromHexString("01010134120a0101");
        ExpectError(() => BoardVmCodec.DecodeRawFrame(compoundFault, 0, compoundFault.Length), "bad_crc", "BVM09 compound bad-CRC and short-body precedence");

        RawPrefixCases(ReadCorpusRows());
        WirePrefixCases(ReadCorpusRows());
    }

    private static void RawPrefixCases(string[][] data)
    {
        var rawFrames = data.Where(row => row[1] == "raw" && row[3].StartsWith("raw=", StringComparison.Ordinal))
            .ToDictionary(row => row[0], row => ParseHex(row[2]), StringComparer.Ordinal);
        var prefixes = data.Where(row => row[0].StartsWith("RAW_TRUNCATE_HELLO_", StringComparison.Ordinal)
            || row[0].StartsWith("RAW_TRUNCATE_PING_", StringComparison.Ordinal)).ToArray();
        Same(prefixes.Length, 30, "raw truncation fixture row count");
        Same(prefixes.Count(row => row[0].StartsWith("RAW_TRUNCATE_HELLO_", StringComparison.Ordinal)),
            18, "HELLO raw truncation fixture count");
        Same(prefixes.Count(row => row[0].StartsWith("RAW_TRUNCATE_PING_", StringComparison.Ordinal)),
            12, "PING raw truncation fixture count");

        foreach (var row in prefixes)
        {
            var hello = row[0].StartsWith("RAW_TRUNCATE_HELLO_", StringComparison.Ordinal);
            var source = rawFrames[hello ? "HELLO_RAW" : "PING_RAW"];
            var suffix = row[0][(hello ? "RAW_TRUNCATE_HELLO_" : "RAW_TRUNCATE_PING_").Length..];
            var length = int.Parse(suffix, NumberStyles.None, CultureInfo.InvariantCulture);
            Same(suffix, length.ToString("D2", CultureInfo.InvariantCulture), row[0] + " canonical prefix index");
            Same(row[1], "raw", row[0] + " operation");
            Check(length < source.Length, row[0] + " is strictly shorter than its raw frame");
            var prefix = source.AsSpan(0, length).ToArray();
            Bytes(ParseHex(row[2]), prefix, row[0] + " is the declared raw strict prefix");
            var expected = length < 8 ? "input_too_short" : "bad_crc";
            Same(row[3], "error=" + expected, row[0] + " literal fixture disposition");
            ExpectError(() => BoardVmCodec.DecodeRawFrame(prefix, 0, prefix.Length), expected, row[0] + " raw decode");
        }
    }

    private static void WirePrefixCases(string[][] data)
    {
        var wireRows = data.Where(row => (row[1] is "frame" or "hello" or "ping")
            && !row[3].StartsWith("error=", StringComparison.Ordinal)).ToArray();
        Same(wireRows.Length, 9, "accepted wire-prefix fixture row count");
        var calls = 0;
        foreach (var row in wireRows)
        {
            var wire = ParseHex(row[2]);
            Same(wire[^1], (byte)0, row[0] + " complete wire terminator");
            for (var length = 0; length < wire.Length; length++)
            {
                var category = length == 0 ? "input_too_short" : "missing_terminator";
                ExpectErrorAt(() => BoardVmCodec.DecodeFrame(wire, 0, length), category, length,
                    $"{row[0]} strict wire prefix {length}");
                calls++;
            }
        }
        Same(calls, 33285, "complete strict wire-prefix call count");
    }

    private static byte[] RawWithVersion(byte version, byte flags)
    {
        var payload = Array.Empty<byte>();
        var raw = new byte[8]; raw[0] = version; raw[1] = flags; raw[2] = 20;
        raw[5] = 0;
        var crc = BoardVmCodec.Crc16(raw.AsSpan(0, 6));
        System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(raw.AsSpan(6), crc);
        return raw;
    }

    private static void UnicodeAndBounds()
    {
        PublicCoverageWitnesses.ByteArrayLimitPrecedesTruncation();
        PublicCoverageWitnesses.StringLimitPrecedesTruncation();
        var limits = new ProtocolLimits(10);
        var hello = new HelloPayload(1, 1, "abc", 0x01020304);
        Bytes(PayloadCodec.EncodeHello(hello, limits), new byte[] { 1, 1, 3, 0x61, 0x62, 0x63, 4, 3, 2, 1 }, "small HELLO encoding");
        var invalidUtf8 = new byte[] { 1, 1, 1, 0xff, 0, 0, 0, 0 };
        ExpectError(() => PayloadCodec.DecodeHello(invalidUtf8, 0, invalidUtf8.Length), "invalid_utf8", "strict invalid UTF-8");
        var replacement = Encoding.UTF8.GetBytes("\uFFFD");
        var replacementHello = new byte[] { 1, 1, 3, replacement[0], replacement[1], replacement[2], 0, 0, 0, 0 };
        Same(PayloadCodec.DecodeHello(replacementHello, 0, replacementHello.Length).HostName, "\uFFFD", "literal replacement scalar");
        var nulPayload = PayloadCodec.EncodeHello(new HelloPayload(1, 1, "\0", 0));
        Same(PayloadCodec.DecodeHello(nulPayload, 0, nulPayload.Length).HostName, "\0", "literal NUL scalar");
        var validSupplementary = new HelloPayload(1, 1, "😀", 0);
        Same(PayloadCodec.DecodeHello(PayloadCodec.EncodeHello(validSupplementary), 0, PayloadCodec.EncodeHello(validSupplementary).Length).HostName, "😀", "supplementary scalar");
        ExpectError(() => PayloadCodec.EncodeHello(new HelloPayload(1, 1, "\uD800", 0)), "invalid_utf8", "isolated UTF-16 high surrogate");
        ExpectError(() => PayloadCodec.EncodeHello(new HelloPayload(1, 1, "\uDC00", 0)), "invalid_utf8", "isolated UTF-16 low surrogate");
        ExpectError(() => PayloadCodec.EncodeHello(new HelloPayload(1, 1, "abcd", 0), new ProtocolLimits(3)), "limit_exceeded", "encoded output cap");
        ExpectError(() => PayloadCodec.EncodeHelloAck(new HelloAckPayload(1, "a", "b", 0, 0, 1), new ProtocolLimits(14)), "limit_exceeded", "aggregate string lower bound before encoding");
        ExpectError(() => BoardValue.String("abc", new ProtocolLimits(4)), "limit_exceeded", "string value constructor cap plus one");
        ExpectError(() => BoardValue.String("\uD800"), "invalid_utf8", "string value rejects isolated high surrogate");
        var noBody = new byte[] { 1, 1, 3 };
        ExpectError(() => PayloadCodec.DecodeHello(noBody, 0, noBody.Length), "input_too_short", "declared string body absent");
        ExpectError(() => PayloadCodec.DecodeHello(new byte[5], 0, 5, new ProtocolLimits(4)), "limit_exceeded", "payload input cap before decode");
        ExpectError(() => PayloadCodec.DecodeHello(new byte[] { 1, 1, 0, 0, 0, 0, 0, 0, 1 }, 0, 9, new ProtocolLimits(9)), "trailing_bytes", "payload consumes exact slice");
        var truncatedBytes = new byte[] { 1, 2, 0, 0, 0, 0, 2, 1 };
        ExpectError(() => PayloadCodec.DecodeProgramChunk(truncatedBytes, 0, truncatedBytes.Length), "input_too_short", "declared chunk body absent");
        ExpectError(() => PayloadCodec.DecodeHelloAck(new byte[] { 1, 1 }, 0, 2), "input_too_short", "HELLO_ACK board-name body absent");
        ExpectError(() => PayloadCodec.DecodeHelloAck(new byte[] { 1, 0, 1 }, 0, 3), "input_too_short", "HELLO_ACK runtime-name body absent");
        ExpectError(() => PayloadCodec.DecodeCapability(new byte[] { 0, 0, 1, 0, 0, 1 }, 0, 6), "input_too_short", "capability name body absent");
        ExpectError(() => PayloadCodec.DecodeCapsHeader(new byte[] { 1 }, 0, 1), "input_too_short", "CAPS board-id body absent");
        ExpectError(() => PayloadCodec.DecodeCapsHeader(new byte[] { 0, 1 }, 0, 2), "input_too_short", "CAPS runtime-id body absent");
        ExpectError(() => PayloadCodec.DecodeError(new byte[] { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1 }, 0, 11), "input_too_short", "ERROR message body absent");
        ExpectError(() => PayloadCodec.DecodeValue(new byte[] { 7, 1 }, 0, 2), "input_too_short", "byte value body absent");
        ExpectError(() => PayloadCodec.DecodeValue(new byte[] { 8, 1 }, 0, 2), "input_too_short", "string value body absent");

        ExpectErrorAt(() => PayloadCodec.DecodeValue(new byte[] { 0xff, 8, 1, 0xff }, 1, 3),
            "invalid_utf8", 3, "public protocol exception offset getter");
        var boundedString = BoardValue.String("abc", new ProtocolLimits(100));
        try
        {
            _ = PayloadCodec.EncodeValue(boundedString, new ProtocolLimits(4));
        }
        catch (ProtocolException error)
        {
            Same(error.Category, "limit_exceeded", "string minimum public output cap");
            Same(error.Detail, 5U, "string minimum public output detail");
            Same(error.Offset, -1, "string minimum public output offset");
            return;
        }
        throw new InvalidOperationException("string minimum public output cap: over-budget string accepted");
    }

    private static void HeaderCountCases()
    {
        PublicCoverageWitnesses.DecodeProgramBeginWithoutLimits();
        PublicCoverageWitnesses.DecodeProgramEndWithoutLimits();
        PublicCoverageWitnesses.DecodeStoreProgramWithoutLimits();
        PublicCoverageWitnesses.DecodePingWithoutLimits();
        PublicCoverageWitnesses.DecodePongWithoutLimits();
        PublicCoverageWitnesses.CapsMaximumCountHeader();
        PublicCoverageWitnesses.ReaderUlebMaximumAndOverflow();
        PublicCoverageWitnesses.CapsFalseStoreFlag();
        PublicCoverageWitnesses.WriterUlebContinuation();
        var caps = new byte[] { 1, (byte)'b', 1, (byte)'r', 0, 0, 0, 0, 1, 2, 1, 0x7f };
        var capsResult = PayloadCodec.DecodeCapsHeader(caps, 0, caps.Length);
        Same(capsResult.Value.CapabilityCount, 127U, "CAPS header count");
        Same(capsResult.BytesConsumed, caps.Length, "CAPS header consumed bytes");
        var run = new byte[] { 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x7f };
        var runResult = PayloadCodec.DecodeRunReportHeader(run, 0, run.Length);
        Same(runResult.Value.ReturnCount, 127U, "RUN header count");
        Same(runResult.BytesConsumed, run.Length, "RUN header consumed bytes");
        var nonzeroFlags = new byte[] { 1, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0 };
        ExpectError(() => PayloadCodec.DecodeRunRequest(nonzeroFlags, 0, nonzeroFlags.Length), "reserved_flags:8", "reserved RUN flags");
        var fullFlags = new CapabilityDescriptor(1, 2, 0x800b, "x");
        Bytes(PayloadCodec.EncodeCapability(fullFlags), new byte[] { 1, 0, 2, 0x0b, 0x80, 1, (byte)'x' }, "capability preserves u16 flags");
        foreach (var flags in new ushort[] { 0x8008, 0x800b })
        {
            var wire = new byte[] { 1, 0, 2, (byte)flags, (byte)(flags >> 8), 1, (byte)'x' };
            var decoded = PayloadCodec.DecodeCapability(wire, 0, wire.Length);
            Same(decoded.Flags, flags, $"capability full u16 flag preservation {flags:x4}");
            Bytes(PayloadCodec.EncodeCapability(decoded), wire, $"capability full u16 flag round-trip {flags:x4}");
        }
    }

    private static void OwnershipCases()
    {
        PublicCoverageWitnesses.UnitAndBooleanBytesAreNonNullEmpty();
        PublicCoverageWitnesses.BoardValueByteArrayNull();
        var source = new byte[] { 1, 2, 3 };
        var value = BoardValue.ByteArray(source);
        source[0] = 9;
        var read = value.Bytes; read[1] = 9;
        Bytes(value.Bytes, new byte[] { 1, 2, 3 }, "value owns byte array");
        var encoded = PayloadCodec.EncodeValue(value);
        encoded[0] = 0xff;
        Same((byte)PayloadCodec.DecodeValue(PayloadCodec.EncodeValue(value), 0, PayloadCodec.EncodeValue(value).Length).Kind, (byte)ValueKind.Bytes, "value encode result is fresh");
        var chunkInput = new byte[] { 4, 5 };
        var chunk = new ProgramChunkPayload(1, 2, chunkInput);
        chunkInput[0] = 8;
        Bytes(chunk.Bytes, new byte[] { 4, 5 }, "chunk owns bytes");
        var exactChunk = new ProgramChunkPayload(1, 0, new byte[] { 7 }, new ProtocolLimits(8));
        Bytes(exactChunk.Bytes, new byte[] { 7 }, "chunk constructor accepts exact configured encoded limit");
        ExpectError(() => new ProgramChunkPayload(1, 0, new byte[] { 7, 8 }, new ProtocolLimits(8)), "limit_exceeded", "chunk constructor rejects encoded limit plus one before copy");
        var exactBytesValue = BoardValue.ByteArray(new byte[] { 1, 2, 3 }, new ProtocolLimits(5));
        Bytes(exactBytesValue.Bytes, new byte[] { 1, 2, 3 }, "byte value constructor accepts exact encoded limit");
        ExpectError(() => BoardValue.ByteArray(new byte[] { 1, 2, 3, 4 }, new ProtocolLimits(5)), "limit_exceeded", "byte value constructor rejects encoded limit plus one before copy");
    }

    private static void TypedRefusals()
    {
        PublicCoverageWitnesses.InvalidProgramBeginFormat();
        PublicCoverageWitnesses.InvalidRunRequestFlags();
        PublicCoverageWitnesses.InvalidRunReportStatus();
        PublicCoverageWitnesses.InvalidStoreBootPolicy();
        PublicCoverageWitnesses.ErrorDefaultEncoding();
        PublicCoverageWitnesses.InvalidErrorString();
        PublicCoverageWitnesses.InvalidLimitsRange();
        PublicCoverageWitnesses.ProgramChunkNullBytes();
        ExpectError(() => PayloadCodec.DecodeHello(null!, 0, 0), "invalid_argument", "payload null rejection");
        ExpectError(() => BoardVmCodec.DecodeRawFrame(null!, 0, 0), "invalid_argument", "raw null rejection");
        ExpectError(() => new ProtocolLimits(65536), "out_of_range", "absolute limit cap");
        ExpectError(() => PayloadCodec.EncodeError(null!), "invalid_argument", "null encoder input");
        Bytes(PayloadCodec.EncodePing(new PingPayload(0x01020304)), new byte[] { 4, 3, 2, 1 }, "direct PING encoder");
    }
}
