// ============================================================================
// CaesarCipherTest.java — Unit Tests for CaesarCipher
// ============================================================================

package com.codingadventures.caesarcipher;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class CaesarCipherTest {

    private CaesarCipherTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "encryptShift0IsIdentity", CaesarCipherTest::encryptShift0IsIdentity);
        test(suite, "encryptShift1", CaesarCipherTest::encryptShift1);
        test(suite, "encryptShift3Classic", CaesarCipherTest::encryptShift3Classic);
        test(suite, "encryptShift13Rot13", CaesarCipherTest::encryptShift13Rot13);
        test(suite, "encryptShift25", CaesarCipherTest::encryptShift25);
        test(suite, "encryptPreservesCase", CaesarCipherTest::encryptPreservesCase);
        test(suite, "encryptNonAlphaPassesThrough", CaesarCipherTest::encryptNonAlphaPassesThrough);
        test(suite, "encryptEmptyString", CaesarCipherTest::encryptEmptyString);
        test(suite, "encryptShift26IsIdentity", CaesarCipherTest::encryptShift26IsIdentity);
        test(suite, "encryptNegativeShift", CaesarCipherTest::encryptNegativeShift);
        test(suite, "encryptLargePositiveShift", CaesarCipherTest::encryptLargePositiveShift);
        test(suite, "decryptShift3", CaesarCipherTest::decryptShift3);
        test(suite, "decryptRoundtrip", CaesarCipherTest::decryptRoundtrip);
        test(suite, "rot13BasicTest", CaesarCipherTest::rot13BasicTest);
        test(suite, "rot13SelfInverse", CaesarCipherTest::rot13SelfInverse);
        test(suite, "rot13NonAlphaUnchanged", CaesarCipherTest::rot13NonAlphaUnchanged);
        test(suite, "bruteForceReturns25Results", CaesarCipherTest::bruteForceReturns25Results);
        test(suite, "bruteForceShiftsAre1Through25", CaesarCipherTest::bruteForceShiftsAre1Through25);
        test(suite, "bruteForceContainsCorrectDecryption", CaesarCipherTest::bruteForceContainsCorrectDecryption);
        test(suite, "bruteForceEmptyString", CaesarCipherTest::bruteForceEmptyString);
        test(suite, "frequencyAnalysisEmptyString", CaesarCipherTest::frequencyAnalysisEmptyString);
        test(suite, "frequencyAnalysisLongEnglishText", CaesarCipherTest::frequencyAnalysisLongEnglishText);
        test(suite, "frequencyAnalysisShift3", CaesarCipherTest::frequencyAnalysisShift3);
        test(suite, "englishFrequenciesLength", CaesarCipherTest::englishFrequenciesLength);
        test(suite, "englishFrequenciesSumToOne", CaesarCipherTest::englishFrequenciesSumToOne);
        test(suite, "eIsTheMostCommonLetter", CaesarCipherTest::eIsTheMostCommonLetter);
        test(suite, "decryptIntMinValueIsCorrect", CaesarCipherTest::decryptIntMinValueIsCorrect);
        test(suite, "decryptInvertsEncryptAtIntExtremes", CaesarCipherTest::decryptInvertsEncryptAtIntExtremes);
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

    // =========================================================================
    // 1. encrypt — basic correctness
    // =========================================================================

    static void encryptShift0IsIdentity() {
        expect(CaesarCipher.encrypt("Hello", 0)).toBe("Hello");
        expect(CaesarCipher.encrypt("ABCXYZ", 0)).toBe("ABCXYZ");
    }

    static void encryptShift1() {
        expect(CaesarCipher.encrypt("A", 1)).toBe("B");
        expect(CaesarCipher.encrypt("Z", 1)).toBe("A");  // wraps
    }

    static void encryptShift3Classic() {
        expect(CaesarCipher.encrypt("HELLO", 3)).toBe("KHOOR");
        expect(CaesarCipher.encrypt("Hello, World!", 3)).toBe("Khoor, Zruog!");
    }

    static void encryptShift13Rot13() {
        expect(CaesarCipher.encrypt("HELLO", 13)).toBe("URYYB");
    }

    static void encryptShift25() {
        // Shift 25 = shift -1 (back one)
        expect(CaesarCipher.encrypt("A", 25)).toBe("Z");
        expect(CaesarCipher.encrypt("BCDEF", 25)).toBe("ABCDE");
    }

    static void encryptPreservesCase() {
        expect(CaesarCipher.encrypt("Hello", 3)).toBe("Khoor");
        expect(CaesarCipher.encrypt("HELLO", 3)).toBe("KHOOR");
        expect(CaesarCipher.encrypt("hello", 3)).toBe("khoor");
    }

    static void encryptNonAlphaPassesThrough() {
        expect(CaesarCipher.encrypt("Hello, World!", 3)).toBe("Khoor, Zruog!");
        expect(CaesarCipher.encrypt("123 !@#", 7)).toBe("123 !@#");
    }

    static void encryptEmptyString() {
        expect(CaesarCipher.encrypt("", 5)).toBe("");
    }

    // =========================================================================
    // 2. shift arithmetic — mod 26 and negatives
    // =========================================================================

    static void encryptShift26IsIdentity() {
        expect(CaesarCipher.encrypt("HELLO", 26)).toBe("HELLO");
        expect(CaesarCipher.encrypt("HELLO", 52)).toBe("HELLO");
    }

    static void encryptNegativeShift() {
        expect(CaesarCipher.encrypt("KHOOR", -3)).toBe("HELLO");
    }

    static void encryptLargePositiveShift() {
        // Shift 29 = shift 3 (29 mod 26)
        expect(CaesarCipher.encrypt("HELLO", 29)).toBe(CaesarCipher.encrypt("HELLO", 3));
    }

    // =========================================================================
    // 3. decrypt
    // =========================================================================

    static void decryptShift3() {
        expect(CaesarCipher.decrypt("KHOOR", 3)).toBe("HELLO");
        expect(CaesarCipher.decrypt("Khoor, Zruog!", 3)).toBe("Hello, World!");
    }

    static void decryptRoundtrip() {
        String[] texts = { "Hello, World!", "ATTACK AT DAWN", "The quick brown fox.", "" };
        int[] shifts = { 1, 3, 13, 25 };
        for (String text : texts) {
            for (int shift : shifts) {
                String roundtrip = CaesarCipher.decrypt(CaesarCipher.encrypt(text, shift), shift);
                if (!text.equals(roundtrip)) {
                    throw new BootstrapAssertionError(
                        "Roundtrip failed for text='" + text + "', shift=" + shift + ", got='" + roundtrip + "'");
                }
            }
        }
    }

    // =========================================================================
    // 4. ROT13
    // =========================================================================

    static void rot13BasicTest() {
        expect(CaesarCipher.rot13("HELLO")).toBe("URYYB");
        expect(CaesarCipher.rot13("URYYB")).toBe("HELLO");
    }

    static void rot13SelfInverse() {
        String[] tests = { "Hello, World!", "Why did the chicken cross the road?", "ABCxyz" };
        for (String text : tests) {
            String roundtrip = CaesarCipher.rot13(CaesarCipher.rot13(text));
            if (!text.equals(roundtrip)) {
                throw new BootstrapAssertionError("ROT13 self-inverse failed for: " + text);
            }
        }
    }

    static void rot13NonAlphaUnchanged() {
        expect(CaesarCipher.rot13("Hello, World!")).toBe("Uryyb, Jbeyq!");
    }

    // =========================================================================
    // 5. bruteForce
    // =========================================================================

    static void bruteForceReturns25Results() {
        List<CaesarCipher.BruteForceResult> results = CaesarCipher.bruteForce("KHOOR");
        expect(results.size()).toBe(25);
    }

    static void bruteForceShiftsAre1Through25() {
        List<CaesarCipher.BruteForceResult> results = CaesarCipher.bruteForce("KHOOR");
        for (int i = 0; i < 25; i++) {
            expect(results.get(i).shift).toBe(i + 1);
        }
    }

    static void bruteForceContainsCorrectDecryption() {
        // "KHOOR" encrypted with shift 3 → plaintext is "HELLO" at shift 3
        List<CaesarCipher.BruteForceResult> results = CaesarCipher.bruteForce("KHOOR");
        boolean found = results.stream().anyMatch(r -> r.shift == 3 && r.text.equals("HELLO"));
        expect(found).toBeTrue();
    }

    static void bruteForceEmptyString() {
        List<CaesarCipher.BruteForceResult> results = CaesarCipher.bruteForce("");
        expect(results.size()).toBe(25);
        for (CaesarCipher.BruteForceResult r : results) {
            expect(r.text).toBe("");
        }
    }

    // =========================================================================
    // 6. frequencyAnalysis
    // =========================================================================

    static void frequencyAnalysisEmptyString() {
        CaesarCipher.FrequencyResult result = CaesarCipher.frequencyAnalysis("");
        expect(result.shift).toBe(0);
        expect(result.text).toBe("");
    }

    static void frequencyAnalysisLongEnglishText() {
        // Encrypt a long English text with shift=13, then recover it
        String plaintext = "The quick brown fox jumps over the lazy dog. " +
            "Pack my box with five dozen liquor jugs. " +
            "How vexingly quick daft zebras jump.";
        String ciphertext = CaesarCipher.encrypt(plaintext, 13);
        CaesarCipher.FrequencyResult result = CaesarCipher.frequencyAnalysis(ciphertext);
        expect(result.shift).toBe(13);
        expect(result.text).toBe(plaintext);
    }

    static void frequencyAnalysisShift3() {
        String plaintext = "In the beginning God created the heavens and the earth. " +
            "The earth was without form and void and darkness was over the face of the deep.";
        String ciphertext = CaesarCipher.encrypt(plaintext, 3);
        CaesarCipher.FrequencyResult result = CaesarCipher.frequencyAnalysis(ciphertext);
        expect(result.shift).toBe(3);
    }

    // =========================================================================
    // 7. ENGLISH_FREQUENCIES constant
    // =========================================================================

    static void englishFrequenciesLength() {
        expect(CaesarCipher.ENGLISH_FREQUENCIES.length).toBe(26);
    }

    static void englishFrequenciesSumToOne() {
        double sum = 0.0;
        for (double f : CaesarCipher.ENGLISH_FREQUENCIES) sum += f;
        if (Math.abs(sum - 1.0) > 0.001) {
            throw new BootstrapAssertionError("Frequencies should sum to ~1.0, got " + sum);
        }
    }

    static void eIsTheMostCommonLetter() {
        // E (index 4) should have the highest frequency
        double eFreq = CaesarCipher.ENGLISH_FREQUENCIES[4];  // 'E'
        for (int i = 0; i < 26; i++) {
            if (i != 4 && eFreq < CaesarCipher.ENGLISH_FREQUENCIES[i]) {
                throw new BootstrapAssertionError(
                    "E should be most frequent; index " + i + " had higher freq");
            }
        }
    }

    // SEC-010: decrypt used to be encrypt(text, -shift). In Java, -Integer.MIN_VALUE
    // silently wraps back to Integer.MIN_VALUE (two's complement has one more
    // negative value than positive), and encrypt then reduces that to
    // (-2^31 mod 26) = 2: a forward shift of 2 where a backward shift of 2 was
    // needed. Wrong plaintext, no exception.
    //
    // By hand: 2^31 mod 26 = 24, so MIN_VALUE is congruent to +2; undoing it
    // shifts by -2, and "ABC" becomes "YZA".
    static void decryptIntMinValueIsCorrect() {
        expect(CaesarCipher.decrypt("ABC", Integer.MIN_VALUE)).toBe("YZA");
        expect(CaesarCipher.decrypt("abc", Integer.MIN_VALUE)).toBe("yza");
    }

    static void decryptInvertsEncryptAtIntExtremes() {
        String text = "Hello, World! xyz XYZ";
        int[] shifts = {Integer.MIN_VALUE, Integer.MIN_VALUE + 1, -1, 0, 25, 26, Integer.MAX_VALUE};
        for (int shift : shifts) {
            String roundtrip = CaesarCipher.decrypt(CaesarCipher.encrypt(text, shift), shift);
            if (!text.equals(roundtrip)) {
                throw new BootstrapAssertionError("round trip failed for shift " + shift);
            }
        }
    }
}
