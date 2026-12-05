using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.RespProtocol.Tests;

public static class RespProtocolTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
        }

        Suite suite = new();
        Register(suite, "encodes-and-decodes-resp2-values", EncodesAndDecodesResp2Values);
        Register(suite, "round-trips-command-arrays", RoundTripsCommandArrays);
        Register(suite, "decodes-inline-commands-and-blank-lines", DecodesInlineCommandsAndBlankLines);
        Register(suite, "supports-incremental-buffering", SupportsIncrementalBuffering);
        Register(suite, "decodes-multiple-concatenated-messages", DecodesMultipleConcatenatedMessages);
        Register(suite, "supports-null-values-and-array-helpers", SupportsNullValuesAndArrayHelpers);
        Register(suite, "handles-partial-and-invalid-frames", HandlesPartialAndInvalidFrames);
        Register(suite, "decoder-surfaces-errors-and-empty-queue", DecoderSurfacesErrorsAndEmptyQueue);
        Register(suite, "rejects-unsupported-encode-types", RejectsUnsupportedEncodeTypes);
        return RunMain.Run(suite, args);
    }

    private static void Register(Suite suite, string id, Action body) =>
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });

    private static T ExpectType<T>(object? value)
    {
        Expect(value).ToBeInstanceOf<T>();
        return (T)value!;
    }

    private static void EncodesAndDecodesResp2Values()
    {
        AssertSimpleString(RespProtocol.Decode(RespProtocol.Encode(RespProtocol.SimpleString("OK"))), "OK");
        AssertError(RespProtocol.Decode(RespProtocol.Encode(RespProtocol.ErrorValue("ERR boom"))), "ERR boom");
        AssertInteger(RespProtocol.Decode(RespProtocol.Encode(RespProtocol.Integer(42))), 42);
        AssertBulkString(RespProtocol.Decode(RespProtocol.Encode(RespProtocol.BulkString("foo"))), "foo");
    }

    private static void RoundTripsCommandArrays()
    {
        var frame = RespProtocol.Array(
        [
            RespProtocol.BulkString("SET"),
            RespProtocol.BulkString("counter"),
            RespProtocol.BulkString("1")
        ]);

        var result = RespProtocol.Decode(RespProtocol.Encode(frame));
        Expect(result).ToNotBeNull();
        var decoded = ExpectType<RespArray>(result!.Value);
        Expect(decoded.Value).ToNotBeNull();
        Expect(decoded.Value!.Count).ToBe(3);
    }

    private static void DecodesInlineCommandsAndBlankLines()
    {
        var ping = RespProtocol.Decode("PING\r\n");
        var blank = RespProtocol.Decode("   \r\n");

        Expect(ping).ToNotBeNull();
        Expect(blank).ToNotBeNull();
        Expect(ping!.Consumed).ToBe(6);
        Expect(blank!.Consumed).ToBe(5);
    }

    private static void SupportsIncrementalBuffering()
    {
        var decoder = new RespDecoder();
        decoder.Feed("*2\r\n$4\r\nPING\r\n$5\r\nhello\r\n");
        Expect(decoder.HasMessage()).ToBeTrue();
        var message = ExpectType<RespArray>(decoder.GetMessage());
        Expect(message.Value).ToNotBeNull();
        Expect(message.Value!.Count).ToBe(2);
    }

    private static void DecodesMultipleConcatenatedMessages()
    {
        var bytes = RespProtocol.Encode(RespProtocol.SimpleString("OK"));
        var combined = new byte[bytes.Length * 2];
        Buffer.BlockCopy(bytes, 0, combined, 0, bytes.Length);
        Buffer.BlockCopy(bytes, 0, combined, bytes.Length, bytes.Length);

        var result = RespProtocol.DecodeAll(combined);
        Expect(result.Values.Count).ToBe(2);
        Expect(result.Consumed).ToBe(combined.Length);
    }

    private static void SupportsNullValuesAndArrayHelpers()
    {
        var bulk = ExpectType<RespBulkString>(RespProtocol.Decode("$-1\r\n")!.Value);
        Expect(bulk.Value).ToBeNull();

        var array = ExpectType<RespArray>(RespProtocol.Decode("*-1\r\n")!.Value);
        Expect(array.Value).ToBeNull();

        var combined = RespProtocol.ConcatBytes([RespProtocol.EncodeInteger(1), RespProtocol.EncodeBulkString("a")]);
        Expect(Encoding.UTF8.GetString(combined)).ToBe(":1\r\n$1\r\na\r\n");
    }

    private static void HandlesPartialAndInvalidFrames()
    {
        Expect(RespProtocol.Decode("$5\r\nhel")).ToBeNull();
        Expect(RespProtocol.Decode("*2\r\n$4\r\nPING\r\n$5\r\nhel")).ToBeNull();
        Expect(() => RespProtocol.Decode(":abc\r\n")).ToThrow<RespDecodeError>();
        Expect(() => RespProtocol.Decode("$-2\r\n")).ToThrow<RespDecodeError>();
        Expect(() => RespProtocol.Decode("*-2\r\n")).ToThrow<RespDecodeError>();
        Expect(() => RespProtocol.Decode("$3\r\nabcx\r\n")).ToThrow<RespDecodeError>();
    }

    private static void DecoderSurfacesErrorsAndEmptyQueue()
    {
        var decoder = new RespDecoder();
        decoder.Feed("PING\r\n");
        Expect(decoder.HasMessage()).ToBeTrue();
        ExpectType<RespArray>(decoder.GetMessage());
        Expect(decoder.HasMessage()).ToBeFalse();
        Expect(() => decoder.GetMessage()).ToThrow<RespDecodeError>();

        Expect(() => decoder.Feed(":oops\r\n")).ToThrow<RespDecodeError>();
    }

    private static void RejectsUnsupportedEncodeTypes()
    {
        Expect(() => RespProtocol.Encode(new UnknownRespValue())).ToThrow<RespEncodeError>();
    }

    private static void AssertSimpleString(RespDecodeResult? result, string expected)
    {
        Expect(result).ToNotBeNull();
        var value = ExpectType<RespSimpleString>(result!.Value);
        Expect(value.Value).ToBe(expected);
    }

    private static void AssertError(RespDecodeResult? result, string expected)
    {
        Expect(result).ToNotBeNull();
        var value = ExpectType<RespErrorValue>(result!.Value);
        Expect(value.Value).ToBe(expected);
    }

    private static void AssertInteger(RespDecodeResult? result, long expected)
    {
        Expect(result).ToNotBeNull();
        var value = ExpectType<RespInteger>(result!.Value);
        Expect(value.Value).ToBe(expected);
    }

    private static void AssertBulkString(RespDecodeResult? result, string expected)
    {
        Expect(result).ToNotBeNull();
        var value = ExpectType<RespBulkString>(result!.Value);
        Expect(value.Value).ToBe(expected);
    }

    private sealed class UnknownRespValue() : RespValue("unknown");
}
