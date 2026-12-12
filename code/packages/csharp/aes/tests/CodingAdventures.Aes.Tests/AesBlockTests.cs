using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Aes.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="AesBlock"/>.
/// Exercises FIPS 197 known-answer vectors across AES-128/192/256, multi-key
/// round-tripping, and input validation.
/// </summary>
public static class AesBlockTests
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

        (string Id, string KeyHex, string PlainHex, string CipherHex)[] vectors =
        {
            (
                "aes/known-vector-fips197-128-example",
                "2b7e151628aed2a6abf7158809cf4f3c",
                "3243f6a8885a308d313198a2e0370734",
                "3925841d02dc09fbdc118597196a0b32"
            ),
            (
                "aes/known-vector-fips197-128-appendix-c1",
                "000102030405060708090a0b0c0d0e0f",
                "00112233445566778899aabbccddeeff",
                "69c4e0d86a7b0430d8cdb78070b4c55a"
            ),
            (
                "aes/known-vector-fips197-192-appendix-c2",
                "000102030405060708090a0b0c0d0e0f1011121314151617",
                "00112233445566778899aabbccddeeff",
                "dda97ca4864cdfe06eaf70a0ec0d7191"
            ),
            (
                "aes/known-vector-nist-256-cbc-iv0",
                "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
                "6bc1bee22e409f96e93d7e117393172a",
                "f3eed1bdb5d2a03c064b5a7e3db181f8"
            ),
            (
                "aes/known-vector-fips197-256-appendix-c3",
                "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
                "00112233445566778899aabbccddeeff",
                "8ea2b7ca516745bfeafc49904b496089"
            ),
        };

        foreach ((string id, string keyHex, string plainHex, string cipherHex) in vectors)
        {
            suite.Add(id, _ =>
            {
                byte[] key = Convert.FromHexString(keyHex);
                byte[] plaintext = Convert.FromHexString(plainHex);
                byte[] ciphertext = Convert.FromHexString(cipherHex);

                Expect(AesBlock.EncryptBlock(plaintext, key)).ToEqual(ciphertext);
                Expect(AesBlock.DecryptBlock(ciphertext, key)).ToEqual(plaintext);
                return Verdict.Pass;
            });
        }

        suite.Add("aes/round-trips-across-key-sizes", _ =>
        {
            foreach (int keyLength in new[] { 16, 24, 32 })
            {
                byte[] key = Enumerable.Range(0, keyLength).Select(value => (byte)value).ToArray();
                byte[] plaintext = Enumerable.Range(0, 16).Select(value => (byte)(255 - value)).ToArray();

                Expect(AesBlock.DecryptBlock(AesBlock.EncryptBlock(plaintext, key), key)).ToEqual(plaintext);
            }

            return Verdict.Pass;
        });

        suite.Add("aes/validation-rejects-invalid-inputs", _ =>
        {
            byte[] key = new byte[16];
            byte[] block = new byte[16];

            Expect(() => AesBlock.EncryptBlock(null!, key)).ToThrow<ArgumentNullException>();
            Expect(() => AesBlock.DecryptBlock(block, null!)).ToThrow<ArgumentNullException>();
            Expect(() => AesBlock.EncryptBlock(new byte[15], key)).ToThrow<ArgumentException>();
            Expect(() => AesBlock.DecryptBlock(new byte[17], key)).ToThrow<ArgumentException>();
            Expect(() => AesBlock.EncryptBlock(block, new byte[10])).ToThrow<ArgumentException>();
            Expect(() => AesBlock.DecryptBlock(block, new byte[20])).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        return suite;
    }
}
