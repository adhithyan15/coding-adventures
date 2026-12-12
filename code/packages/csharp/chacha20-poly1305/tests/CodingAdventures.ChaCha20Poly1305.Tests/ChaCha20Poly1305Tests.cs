using System.Security.Cryptography;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Cipher = CodingAdventures.ChaCha20Poly1305.ChaCha20Poly1305;

namespace CodingAdventures.ChaCha20Poly1305.Tests;

public static class ChaCha20Poly1305Tests
{
    private static readonly byte[] ChaChaKey = Hex(
        "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
    private static readonly byte[] ChaChaNonce = Hex("000000000000004a00000000");
    private static readonly byte[] ChaChaPlaintext = Encoding.ASCII.GetBytes(
        "Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.");
    private static readonly byte[] ChaChaCiphertext = Hex(
        "6e2e359a2568f98041ba0728dd0d6981e97e7aec1d4360c20a27afccfd9fae0b" +
        "f91b65c5524733ab8f593dabcd62b3571639d624e65152ab8f530c359f0861d8" +
        "07ca0dbf500d6a6156a38e088a22b65e52bc514d16ccf806818ce91ab7793736" +
        "5af90bbf74a35be6b40b8eedf2785e42874d");
    private static readonly byte[] AeadKey = Hex(
        "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f");
    private static readonly byte[] AeadNonce = Hex("070000004041424344454647");
    private static readonly byte[] AeadAad = Hex("50515253c0c1c2c3c4c5c6c7");
    private static readonly byte[] AeadCiphertext = Hex(
        "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d6" +
        "3dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b36" +
        "92ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc" +
        "3ff4def08e4b7a9de576d26586cec64b6116");
    private static readonly byte[] AeadTag = Hex("1ae10b594f09e26a7e902ecbd0600691");

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain handles stdout usability checks.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();
        suite.Add("chacha20-poly1305/block-matches-rfc8439-section-2-3-2", _ => { BlockMatchesRfc8439Section232(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/stream-cipher-matches-rfc8439-section-2-4-2", _ => { StreamCipherMatchesRfc8439Section242(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/stream-cipher-is-symmetric-across-multiple-blocks", _ => { StreamCipherIsSymmetricAcrossMultipleBlocks(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/poly1305-matches-rfc8439-section-2-5-2", _ => { Poly1305MatchesRfc8439Section252(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/poly1305-handles-empty-and-partial-blocks", _ => { Poly1305HandlesEmptyAndPartialBlocks(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/aead-encrypt-matches-rfc8439-section-2-8-2", _ => { AeadEncryptMatchesRfc8439Section282(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/aead-decrypt-matches-rfc8439-section-2-8-2", _ => { AeadDecryptMatchesRfc8439Section282(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/aead-round-trips-empty-and-large-plaintexts", _ => { AeadRoundTripsEmptyAndLargePlaintexts(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/tampered-ciphertext-is-rejected", _ => { TamperedCiphertextIsRejected(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/tampered-tag-and-wrong-aad-are-rejected", _ => { TamperedTagAndWrongAadAreRejected(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/invalid-key-lengths-are-rejected", _ => { InvalidKeyLengthsAreRejected(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/invalid-nonce-and-tag-lengths-are-rejected", _ => { InvalidNonceAndTagLengthsAreRejected(); return Verdict.Pass; });
        suite.Add("chacha20-poly1305/null-data-inputs-are-rejected", _ => { NullDataInputsAreRejected(); return Verdict.Pass; });
        return suite;
    }

    private static void BlockMatchesRfc8439Section232()
    {
        var block = Cipher.ChaCha20Block(
            ChaChaKey,
            1,
            Hex("000000090000004a00000000"));

        Expect(block.Length).ToBe(64);
        Expect(block[..16]).ToEqual(Hex("10f1e7e4d13b5915500fdd1fa32071c4"));
    }

    private static void StreamCipherMatchesRfc8439Section242()
    {
        Expect(Cipher.ChaCha20Encrypt(ChaChaPlaintext, ChaChaKey, ChaChaNonce, 1))
            .ToEqual(ChaChaCiphertext);
    }

    private static void StreamCipherIsSymmetricAcrossMultipleBlocks()
    {
        var plaintext = Enumerable.Range(0, 512).Select(index => (byte)index).ToArray();
        var encrypted = Cipher.ChaCha20Encrypt(plaintext, ChaChaKey, ChaChaNonce, 7);

        Expect(Cipher.ChaCha20Encrypt(encrypted, ChaChaKey, ChaChaNonce, 7)).ToEqual(plaintext);
        Expect(Cipher.ChaCha20Encrypt([], ChaChaKey, ChaChaNonce)).ToHaveLength(0);
    }

    private static void Poly1305MatchesRfc8439Section252()
    {
        Expect(Cipher.Poly1305Mac(
            Encoding.ASCII.GetBytes("Cryptographic Forum Research Group"),
            Hex("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b")))
            .ToEqual(Hex("a8061dc1305136c6c22b8baf0c0127a9"));
    }

    private static void Poly1305HandlesEmptyAndPartialBlocks()
    {
        var key = Enumerable.Range(0, 32).Select(index => (byte)index).ToArray();
        Expect(Cipher.Poly1305Mac([], key).Length).ToBe(16);
        Expect(Cipher.Poly1305Mac([0], key)).Not.ToEqual(Cipher.Poly1305Mac([0, 0], key));
    }

    private static void AeadEncryptMatchesRfc8439Section282()
    {
        var result = Cipher.AeadEncrypt(ChaChaPlaintext, AeadKey, AeadNonce, AeadAad);
        Expect(result.Ciphertext).ToEqual(AeadCiphertext);
        Expect(result.Tag).ToEqual(AeadTag);
    }

    private static void AeadDecryptMatchesRfc8439Section282()
    {
        Expect(Cipher.AeadDecrypt(AeadCiphertext, AeadKey, AeadNonce, AeadAad, AeadTag))
            .ToEqual(ChaChaPlaintext);
    }

    private static void AeadRoundTripsEmptyAndLargePlaintexts()
    {
        var key = Enumerable.Range(0, 32).Select(index => (byte)index).ToArray();
        var nonce = Enumerable.Range(0, 12).Select(index => (byte)index).ToArray();
        foreach (var plaintext in new[] { Array.Empty<byte>(), Enumerable.Repeat((byte)0x41, 1024).ToArray() })
        {
            var result = Cipher.AeadEncrypt(plaintext, key, nonce, null);
            Expect(Cipher.AeadDecrypt(result.Ciphertext, key, nonce, null, result.Tag)).ToEqual(plaintext);
        }
    }

    private static void TamperedCiphertextIsRejected()
    {
        var result = Cipher.AeadEncrypt(Encoding.ASCII.GetBytes("secret"), AeadKey, AeadNonce, AeadAad);
        result.Ciphertext[0] ^= 1;

        Expect(() => Cipher.AeadDecrypt(result.Ciphertext, AeadKey, AeadNonce, AeadAad, result.Tag))
            .ToThrow<CryptographicException>();
    }

    private static void TamperedTagAndWrongAadAreRejected()
    {
        var result = Cipher.AeadEncrypt(Encoding.ASCII.GetBytes("secret"), AeadKey, AeadNonce, AeadAad);
        var badTag = result.Tag.ToArray();
        badTag[^1] ^= 1;

        Expect(() => Cipher.AeadDecrypt(result.Ciphertext, AeadKey, AeadNonce, AeadAad, badTag))
            .ToThrow<CryptographicException>();
        Expect(() => Cipher.AeadDecrypt(result.Ciphertext, AeadKey, AeadNonce, [1, 2, 3], result.Tag))
            .ToThrow<CryptographicException>();
    }

    private static void InvalidKeyLengthsAreRejected()
    {
        Expect(() => Cipher.ChaCha20Encrypt([], null!, ChaChaNonce)).ToThrow<ArgumentNullException>();
        Expect(() => Cipher.ChaCha20Encrypt([], new byte[31], ChaChaNonce)).ToThrow<ArgumentException>();
        Expect(() => Cipher.Poly1305Mac([], new byte[33])).ToThrow<ArgumentException>();
    }

    private static void InvalidNonceAndTagLengthsAreRejected()
    {
        Expect(() => Cipher.ChaCha20Encrypt([], ChaChaKey, new byte[11])).ToThrow<ArgumentException>();
        Expect(() => Cipher.AeadDecrypt([], ChaChaKey, ChaChaNonce, [], new byte[15]))
            .ToThrow<ArgumentException>();
    }

    private static void NullDataInputsAreRejected()
    {
        Expect(() => Cipher.ChaCha20Encrypt(null!, ChaChaKey, ChaChaNonce)).ToThrow<ArgumentNullException>();
        Expect(() => Cipher.Poly1305Mac(null!, ChaChaKey)).ToThrow<ArgumentNullException>();
        Expect(() => Cipher.AeadEncrypt(null!, ChaChaKey, ChaChaNonce)).ToThrow<ArgumentNullException>();
        Expect(() => Cipher.AeadDecrypt(null!, ChaChaKey, ChaChaNonce, [], new byte[16]))
            .ToThrow<ArgumentNullException>();
    }

    private static byte[] Hex(string value) => Convert.FromHexString(value);
}
