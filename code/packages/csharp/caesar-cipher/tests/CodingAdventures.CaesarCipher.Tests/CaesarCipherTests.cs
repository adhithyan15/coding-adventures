using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.CaesarCipher.Tests;

public static class CaesarCipherTests
{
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
        suite.Add("caesar-cipher/encrypt-and-decrypt-handle-known-examples", _ => { EncryptAndDecryptHandleKnownExamples(); return Verdict.Pass; });
        suite.Add("caesar-cipher/encrypt-respects-wrapping-and-negative-shifts", _ => { EncryptRespectsWrappingAndNegativeShifts(); return Verdict.Pass; });
        suite.Add("caesar-cipher/round-trips-across-many-shifts", _ => { RoundTripsAcrossManyShifts(); return Verdict.Pass; });
        suite.Add("caesar-cipher/rot13-is-self-inverse", _ => { Rot13IsSelfInverse(); return Verdict.Pass; });
        suite.Add("caesar-cipher/non-ascii-characters-pass-through", _ => { NonAsciiCharactersPassThrough(); return Verdict.Pass; });
        suite.Add("caesar-cipher/brute-force-returns-all-candidates", _ => { BruteForceReturnsAllCandidates(); return Verdict.Pass; });
        suite.Add("caesar-cipher/brute-force-handles-empty-and-non-alphabetic-input", _ => { BruteForceHandlesEmptyAndNonAlphabeticInput(); return Verdict.Pass; });
        suite.Add("caesar-cipher/frequency-analysis-finds-known-shifts", _ => { FrequencyAnalysisFindsKnownShifts(); return Verdict.Pass; });
        suite.Add("caesar-cipher/frequency-analysis-handles-low-signal-inputs", _ => { FrequencyAnalysisHandlesLowSignalInputs(); return Verdict.Pass; });
        suite.Add("caesar-cipher/english-frequency-table-matches-expectations", _ => { EnglishFrequencyTableMatchesExpectations(); return Verdict.Pass; });
        suite.Add("caesar-cipher/decrypt-int-min-value-is-correct", _ => { DecryptIntMinValueIsCorrect(); return Verdict.Pass; });

        (string Label, int Shift)[] extremeShifts =
        [
            ("int-min", int.MinValue),
            ("int-min-plus-1", int.MinValue + 1),
            ("minus-1", -1),
            ("0", 0),
            ("25", 25),
            ("26", 26),
            ("int-max", int.MaxValue),
        ];
        foreach ((string label, int shift) in extremeShifts)
        {
            suite.Add($"caesar-cipher/decrypt-inverts-encrypt-at-int-extremes/{label}", _ => { DecryptInvertsEncryptAtIntExtremes(shift); return Verdict.Pass; });
        }

        return suite;
    }

    private static void EncryptAndDecryptHandleKnownExamples()
    {
        Expect(CaesarCipher.Encrypt("HELLO", 3)).ToBe("KHOOR");
        Expect(CaesarCipher.Encrypt("hello", 3)).ToBe("khoor");
        Expect(CaesarCipher.Encrypt("Hello, World!", 3)).ToBe("Khoor, Zruog!");
        Expect(CaesarCipher.Decrypt("KHOOR", 3)).ToBe("HELLO");
        Expect(CaesarCipher.Decrypt("Khoor, Zruog!", 3)).ToBe("Hello, World!");
    }

    private static void EncryptRespectsWrappingAndNegativeShifts()
    {
        Expect(CaesarCipher.Encrypt("abc XYZ 123!", 0)).ToBe("abc XYZ 123!");
        Expect(CaesarCipher.Encrypt("Wrap around test", 26)).ToBe("Wrap around test");
        Expect(CaesarCipher.Encrypt("Double wrap", 52)).ToBe("Double wrap");
        Expect(CaesarCipher.Encrypt("ABC", -1)).ToBe("ZAB");
        Expect(CaesarCipher.Encrypt("ABC", -27)).ToBe("ZAB");
        Expect(CaesarCipher.Encrypt("XYZ", 3)).ToBe("ABC");
    }

    private static void RoundTripsAcrossManyShifts()
    {
        var original = "The Quick Brown Fox Jumps Over The Lazy Dog! 123";
        for (var shift = -30; shift <= 30; shift++)
        {
            var encrypted = CaesarCipher.Encrypt(original, shift);
            var decrypted = CaesarCipher.Decrypt(encrypted, shift);
            Expect(decrypted).ToBe(original);
        }
    }

    private static void Rot13IsSelfInverse()
    {
        var text = "The Quick Brown Fox! 123";
        Expect(CaesarCipher.Rot13(CaesarCipher.Rot13(text))).ToBe(text);
        Expect(CaesarCipher.Rot13(text)).ToBe(CaesarCipher.Encrypt(text, 13));
    }

    private static void NonAsciiCharactersPassThrough()
    {
        const string original = "Cafe\u0301 costs $3.50 \u2764";
        var encrypted = CaesarCipher.Encrypt(original, 7);
        var decrypted = CaesarCipher.Decrypt(encrypted, 7);
        Expect(decrypted).ToBe(original);
    }

    private static void BruteForceReturnsAllCandidates()
    {
        var results = CaesarCipher.BruteForce("KHOOR");
        Expect(results.Count).ToBe(25);
        Expect(results[2].Shift).ToBe(3);
        Expect(results[2].Plaintext).ToBe("HELLO");
        foreach (var result in results)
        {
            Expect(result.Shift).ToBeGreaterThanOrEqual(1);
            Expect(result.Shift).ToBeLessThanOrEqual(25);
        }
    }

    private static void BruteForceHandlesEmptyAndNonAlphabeticInput()
    {
        var emptyResults = CaesarCipher.BruteForce("");
        Expect(emptyResults.Count).ToBe(25);
        foreach (var result in emptyResults)
        {
            Expect(result.Plaintext).ToBe("");
        }

        var punctuationResults = CaesarCipher.BruteForce("123!!!");
        foreach (var result in punctuationResults)
        {
            Expect(result.Plaintext).ToBe("123!!!");
        }
    }

    private static void FrequencyAnalysisFindsKnownShifts()
    {
        var plaintext = "THE QUICK BROWN FOX JUMPS OVER THE LAZY DOG";
        var ciphertext = CaesarCipher.Encrypt(plaintext, 3);
        var (shift, decoded) = CaesarCipher.FrequencyAnalysis(ciphertext);
        Expect(shift).ToBe(3);
        Expect(decoded).ToBe(plaintext);

        plaintext = "IN CRYPTOGRAPHY A CAESAR CIPHER ALSO KNOWN AS SHIFT CIPHER IS ONE OF THE SIMPLEST AND MOST WIDELY KNOWN ENCRYPTION TECHNIQUES";
        ciphertext = CaesarCipher.Encrypt(plaintext, 17);
        (shift, decoded) = CaesarCipher.FrequencyAnalysis(ciphertext);
        Expect(shift).ToBe(17);
        Expect(decoded).ToBe(plaintext);
    }

    private static void FrequencyAnalysisHandlesLowSignalInputs()
    {
        var (shift, decoded) = CaesarCipher.FrequencyAnalysis("");
        Expect(shift).ToBeGreaterThanOrEqual(1);
        Expect(shift).ToBeLessThanOrEqual(25);
        Expect(decoded).ToBe("");

        (shift, decoded) = CaesarCipher.FrequencyAnalysis("12345!@#$%");
        Expect(shift).ToBe(1);
        Expect(decoded).ToBe("12345!@#$%");

        (shift, _) = CaesarCipher.FrequencyAnalysis("EEEEEEEEEEE");
        Expect(shift).ToBeGreaterThanOrEqual(1);
        Expect(shift).ToBeLessThanOrEqual(25);
    }

    private static void EnglishFrequencyTableMatchesExpectations()
    {
        Expect(CaesarCipher.EnglishFrequencies.Count).ToBe(26);
        var sum = CaesarCipher.EnglishFrequencies.Sum();
        Expect(sum).ToBeGreaterThanOrEqual(0.99);
        Expect(sum).ToBeLessThanOrEqual(1.01);

        var eFrequency = CaesarCipher.EnglishFrequencies[4];
        for (var i = 0; i < CaesarCipher.EnglishFrequencies.Count; i++)
        {
            Expect(CaesarCipher.EnglishFrequencies[i] > 0.0).ToBeTrue();
            if (i != 4)
            {
                Expect(eFrequency > CaesarCipher.EnglishFrequencies[i]).ToBeTrue();
            }
        }
    }

    // SEC-010: Decrypt used to be Encrypt(text, -shift). -int.MinValue does not
    // fit in an int; in the default unchecked context it wraps back to
    // int.MinValue, and Encrypt then reduces that to (-2^31 mod 26) = 2, which
    // shifts FORWARD by 2 instead of back by 2. The answer was silently wrong.
    //
    // Expected value, worked by hand: 2^31 mod 26 = 24, so int.MinValue is
    // congruent to -24, i.e. to +2. Undoing a +2 shift means shifting by -2, so
    // "ABC" must decrypt to "YZA".
    private static void DecryptIntMinValueIsCorrect()
    {
        Expect(CaesarCipher.Decrypt("ABC", int.MinValue)).ToBe("YZA");
        Expect(CaesarCipher.Decrypt("abc", int.MinValue)).ToBe("yza");
    }

    private static void DecryptInvertsEncryptAtIntExtremes(int shift)
    {
        const string text = "Hello, World! xyz XYZ";
        Expect(CaesarCipher.Decrypt(CaesarCipher.Encrypt(text, shift), shift)).ToBe(text);
    }
}
