using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.WasmLeb128;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.WasmLeb128.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="WasmLeb128"/>.
/// Exercises unsigned and signed LEB128 encoding, decoding, offsets, and error handling
/// without external test framework dependencies.
/// </summary>
public static class WasmLeb128Tests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("wasm-leb128/has-version", _ =>
        {
            Expect(WasmLeb128Version.VERSION).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/error-is-exception-subclass", _ =>
        {
            var error = new LEB128Error("test");
            Expect(error).ToBeInstanceOf<LEB128Error>();
            Expect(error.Message).ToBe("test");
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/decode-unsigned-common-vectors", _ =>
        {
            Expect(WasmLeb128.DecodeUnsigned(new byte[] { 0x00 })).ToBe((0u, 1));
            Expect(WasmLeb128.DecodeUnsigned(new byte[] { 0x03 })).ToBe((3u, 1));
            Expect(WasmLeb128.DecodeUnsigned(new byte[] { 0xE5, 0x8E, 0x26 })).ToBe((624485u, 3));
            Expect(WasmLeb128.DecodeUnsigned(new byte[] { 0xFF, 0xFF, 0xFF, 0xFF, 0x0F })).ToBe((uint.MaxValue, 5));
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/decode-unsigned-supports-offsets", _ =>
        {
            var data = new byte[] { 0xAA, 0xE5, 0x8E, 0x26, 0xBB };
            Expect(WasmLeb128.DecodeUnsigned(data, 1)).ToBe((624485u, 3));
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/decode-unsigned-rejects-invalid-sequences", _ =>
        {
            Expect(() => WasmLeb128.DecodeUnsigned(Array.Empty<byte>())).ToThrow<LEB128Error>();
            Expect(() => WasmLeb128.DecodeUnsigned(new byte[] { 0x80, 0x80 })).ToThrow<LEB128Error>();
            Expect(() => WasmLeb128.DecodeUnsigned(new byte[] { 0x80, 0x80, 0x80, 0x80, 0x80, 0x01 })).ToThrow<LEB128Error>();
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/decode-signed-common-vectors", _ =>
        {
            Expect(WasmLeb128.DecodeSigned(new byte[] { 0x00 })).ToBe((0, 1));
            Expect(WasmLeb128.DecodeSigned(new byte[] { 0x7E })).ToBe((-2, 1));
            Expect(WasmLeb128.DecodeSigned(new byte[] { 0xFF, 0xFF, 0xFF, 0xFF, 0x07 })).ToBe((int.MaxValue, 5));
            Expect(WasmLeb128.DecodeSigned(new byte[] { 0x80, 0x80, 0x80, 0x80, 0x78 })).ToBe((int.MinValue, 5));
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/decode-signed-offsets-and-errors", _ =>
        {
            Expect(WasmLeb128.DecodeSigned(new byte[] { 0xFF, 0x7E, 0x00 }, 1)).ToBe((-2, 1));
            Expect(() => WasmLeb128.DecodeSigned(new byte[] { 0x80, 0x80 })).ToThrow<LEB128Error>();
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/encode-unsigned-common-vectors", _ =>
        {
            Expect(WasmLeb128.EncodeUnsigned(0)).ToEqual(new byte[] { 0x00 });
            Expect(WasmLeb128.EncodeUnsigned(3)).ToEqual(new byte[] { 0x03 });
            Expect(WasmLeb128.EncodeUnsigned(624485)).ToEqual(new byte[] { 0xE5, 0x8E, 0x26 });
            Expect(WasmLeb128.EncodeUnsigned(uint.MaxValue)).ToEqual(new byte[] { 0xFF, 0xFF, 0xFF, 0xFF, 0x0F });
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/encode-signed-common-vectors", _ =>
        {
            Expect(WasmLeb128.EncodeSigned(0)).ToEqual(new byte[] { 0x00 });
            Expect(WasmLeb128.EncodeSigned(3)).ToEqual(new byte[] { 0x03 });
            Expect(WasmLeb128.EncodeSigned(-2)).ToEqual(new byte[] { 0x7E });
            Expect(WasmLeb128.EncodeSigned(int.MaxValue)).ToEqual(new byte[] { 0xFF, 0xFF, 0xFF, 0xFF, 0x07 });
            Expect(WasmLeb128.EncodeSigned(int.MinValue)).ToEqual(new byte[] { 0x80, 0x80, 0x80, 0x80, 0x78 });
            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/round-trips-unsigned-values", _ =>
        {
            uint[] values = [0u, 1u, 63u, 64u, 127u, 128u, 255u, 256u, 16383u, 16384u, 624485u, 1000000u, 0x7FFFFFFFu, uint.MaxValue];
            foreach (var value in values)
            {
                var encoded = WasmLeb128.EncodeUnsigned(value);
                var (decoded, bytesConsumed) = WasmLeb128.DecodeUnsigned(encoded);
                Expect(decoded).ToBe(value);
                Expect(bytesConsumed).ToBe(encoded.Length);
            }

            return Verdict.Pass;
        });

        suite.Add("wasm-leb128/round-trips-signed-values", _ =>
        {
            int[] values = [0, 1, -1, 63, -64, 64, -65, 127, -128, 128, -129, int.MaxValue, int.MinValue, -1000000, -2];
            foreach (var value in values)
            {
                var encoded = WasmLeb128.EncodeSigned(value);
                var (decoded, bytesConsumed) = WasmLeb128.DecodeSigned(encoded);
                Expect(decoded).ToBe(value);
                Expect(bytesConsumed).ToBe(encoded.Length);
            }

            return Verdict.Pass;
        });

        return suite;
    }
}
