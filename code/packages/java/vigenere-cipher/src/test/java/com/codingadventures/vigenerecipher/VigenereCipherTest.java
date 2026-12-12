// ============================================================================
// VigenereCipherTest.java — Unit Tests for VigenereCipher
// ============================================================================

package com.codingadventures.vigenerecipher;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

class VigenereCipherTest {

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    private static void assertClose(double expected, double actual, double delta) {
        if (Double.compare(expected, actual) != 0 && !(Math.abs(expected - actual) <= delta)) {
            throw new BootstrapAssertionError(
                "expected " + actual + " to be within " + delta + " of " + expected);
        }
    }

    static void register(Suite suite) {
        // =====================================================================
        // 1. encrypt — known test vectors
        // =====================================================================

        suite.add("encryptClassicLemon", ctx -> {
            expect(VigenereCipher.encrypt("ATTACKATDAWN", "LEMON")).toBe("LXFOPVEFRNHR");
            return Verdict.PASS;
        });

        suite.add("encryptMixedCase", ctx -> {
            expect(VigenereCipher.encrypt("Hello, World!", "key")).toBe("Rijvs, Uyvjn!");
            return Verdict.PASS;
        });

        suite.add("encryptKeyRepeats", ctx -> {
            expect(VigenereCipher.encrypt("ABCDF", "AB")).toBe("ACCEF");
            expect(VigenereCipher.encrypt("ABCDE", "AB")).toBe("ACCEE");
            return Verdict.PASS;
        });

        suite.add("encryptNonAlphaPassesThrough", ctx -> {
            expect(VigenereCipher.encrypt("Hello, World!", "key")).toBe("Rijvs, Uyvjn!");
            return Verdict.PASS;
        });

        suite.add("encryptNonAlphaDoesNotAdvanceKey", ctx -> {
            expect(VigenereCipher.encrypt("A B", "B")).toBe("B C");
            return Verdict.PASS;
        });

        suite.add("encryptEmptyString", ctx -> {
            expect(VigenereCipher.encrypt("", "KEY")).toBe("");
            return Verdict.PASS;
        });

        suite.add("encryptKeyLongerThanText", ctx -> {
            expect(VigenereCipher.encrypt("A", "LEMON")).toBe("L");
            return Verdict.PASS;
        });

        // =====================================================================
        // 2. decrypt — known test vectors
        // =====================================================================

        suite.add("decryptClassicLemon", ctx -> {
            expect(VigenereCipher.decrypt("LXFOPVEFRNHR", "LEMON")).toBe("ATTACKATDAWN");
            return Verdict.PASS;
        });

        suite.add("decryptMixedCase", ctx -> {
            expect(VigenereCipher.decrypt("Rijvs, Uyvjn!", "key")).toBe("Hello, World!");
            return Verdict.PASS;
        });

        suite.add("decryptEmptyString", ctx -> {
            expect(VigenereCipher.decrypt("", "KEY")).toBe("");
            return Verdict.PASS;
        });

        // =====================================================================
        // 3. roundtrip
        // =====================================================================

        suite.add("roundtripVariousKeys", ctx -> {
            String[] texts = {
                "ATTACKATDAWN", "Hello, World!", "The quick brown fox jumps over the lazy dog.",
                "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
            };
            String[] keys = { "KEY", "LEMON", "A", "SECRETKEY" };
            for (String text : texts) {
                for (String key : keys) {
                    String actual = VigenereCipher.decrypt(VigenereCipher.encrypt(text, key), key);
                    assertTrue(text.equals(actual),
                        "Roundtrip failed for text='" + text + "', key=" + key + ", got='" + actual + "'");
                }
            }
            return Verdict.PASS;
        });

        suite.add("roundtripSingleCharKey", ctx -> {
            String text = "Hello World";
            expect(VigenereCipher.decrypt(VigenereCipher.encrypt(text, "C"), "C")).toBe(text);
            return Verdict.PASS;
        });

        // =====================================================================
        // 4. Input validation
        // =====================================================================

        suite.add("encryptRejectsEmptyKey", ctx -> {
            expectThrown(() -> VigenereCipher.encrypt("Hello", ""))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("encryptRejectsNonAlphaKey", ctx -> {
            expectThrown(() -> VigenereCipher.encrypt("Hello", "KEY1"))
                .toThrow(IllegalArgumentException.class);
            expectThrown(() -> VigenereCipher.encrypt("Hello", "KE Y"))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("decryptRejectsEmptyKey", ctx -> {
            expectThrown(() -> VigenereCipher.decrypt("HELLO", ""))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        // =====================================================================
        // 5. findKeyLength
        // =====================================================================

        suite.add("findKeyLengthForLongText", ctx -> {
            String plaintext =
                "THE ART OF ENCIPHERING AND DECIPHERING MESSAGES HAS A LONG AND STORIED " +
                "HISTORY STRETCHING BACK TO ANCIENT TIMES. THE SPARTANS USED THE SCYTALE, " +
                "JULIUS CAESAR USED A SIMPLE SHIFT CIPHER, AND DURING THE RENAISSANCE THE " +
                "VIGENERE CIPHER WAS CONSIDERED UNBREAKABLE FOR NEARLY THREE HUNDRED YEARS.";
            String ciphertext = VigenereCipher.encrypt(plaintext, "LEMON");
            int keyLen = VigenereCipher.findKeyLength(ciphertext);
            expect(keyLen).toBe(5);
            return Verdict.PASS;
        });

        suite.add("findKeyLengthKey3", ctx -> {
            String plaintext =
                "THE HISTORY OF CRYPTOGRAPHY IS THE HISTORY OF ATTEMPTS TO COMMUNICATE " +
                "PRIVATELY IN THE PRESENCE OF ADVERSARIES. SINCE THE EARLIEST RECORDED " +
                "HISTORY MILITARY COMMANDERS AND DIPLOMATS HAVE USED SECRET CODES TO " +
                "PROTECT SENSITIVE INFORMATION FROM ENEMIES AND RIVALS WHO MIGHT INTERCEPT.";
            String ciphertext = VigenereCipher.encrypt(plaintext, "KEY");
            int keyLen = VigenereCipher.findKeyLength(ciphertext);
            expect(keyLen).toBe(3);
            return Verdict.PASS;
        });

        // =====================================================================
        // 6. findKey
        // =====================================================================

        suite.add("findKeyForLongTextLemon", ctx -> {
            String plaintext =
                "THE ART OF ENCIPHERING AND DECIPHERING MESSAGES HAS A LONG AND STORIED " +
                "HISTORY STRETCHING BACK TO ANCIENT TIMES. THE SPARTANS USED THE SCYTALE, " +
                "JULIUS CAESAR USED A SIMPLE SHIFT CIPHER, AND DURING THE RENAISSANCE THE " +
                "VIGENERE CIPHER WAS CONSIDERED UNBREAKABLE FOR NEARLY THREE HUNDRED YEARS.";
            String ciphertext = VigenereCipher.encrypt(plaintext, "LEMON");
            String recoveredKey = VigenereCipher.findKey(ciphertext, 5);
            expect(recoveredKey).toBe("LEMON");
            return Verdict.PASS;
        });

        suite.add("findKeyForKey3", ctx -> {
            String plaintext =
                "THE HISTORY OF CRYPTOGRAPHY IS THE HISTORY OF ATTEMPTS TO COMMUNICATE " +
                "PRIVATELY IN THE PRESENCE OF ADVERSARIES. SINCE THE EARLIEST RECORDED " +
                "HISTORY MILITARY COMMANDERS AND DIPLOMATS HAVE USED SECRET CODES TO " +
                "PROTECT SENSITIVE INFORMATION FROM ENEMIES AND RIVALS WHO MIGHT INTERCEPT.";
            String ciphertext = VigenereCipher.encrypt(plaintext, "KEY");
            String recoveredKey = VigenereCipher.findKey(ciphertext, 3);
            expect(recoveredKey).toBe("KEY");
            return Verdict.PASS;
        });

        // =====================================================================
        // 7. breakCipher — full automatic attack
        // =====================================================================

        suite.add("breakCipherEndToEnd", ctx -> {
            String plaintext =
                "THE ART OF ENCIPHERING AND DECIPHERING MESSAGES HAS A LONG AND STORIED " +
                "HISTORY STRETCHING BACK TO ANCIENT TIMES. THE SPARTANS USED THE SCYTALE, " +
                "JULIUS CAESAR USED A SIMPLE SHIFT CIPHER, AND DURING THE RENAISSANCE THE " +
                "VIGENERE CIPHER WAS CONSIDERED UNBREAKABLE FOR NEARLY THREE HUNDRED YEARS. " +
                "CHARLES BABBAGE BROKE THE CIPHER IN THE EIGHTEEN FIFTIES USING THE INDEX.";
            String ciphertext = VigenereCipher.encrypt(plaintext, "LEMON");
            VigenereCipher.BreakResult result = VigenereCipher.breakCipher(ciphertext);
            expect(result.key).toBe("LEMON");
            expect(result.plaintext).toBe(plaintext);
            return Verdict.PASS;
        });

        // =====================================================================
        // 8. ENGLISH_FREQUENCIES
        // =====================================================================

        suite.add("englishFrequenciesLength", ctx -> {
            expect(VigenereCipher.ENGLISH_FREQUENCIES.length).toBe(26);
            return Verdict.PASS;
        });

        suite.add("englishFrequenciesSumToOne", ctx -> {
            double sum = 0.0;
            for (double f : VigenereCipher.ENGLISH_FREQUENCIES) sum += f;
            assertClose(1.0, sum, 0.001);
            return Verdict.PASS;
        });

        suite.add("cr03AsciiAndExactKeyLength", ctx -> {
            String plaintext = "Hello, 😀Wörld!";
            String ciphertext = "Rijvs, 😀Uöbpb!";
            expect(VigenereCipher.encrypt(plaintext, "kEy")).toBe(ciphertext);
            expect(VigenereCipher.decrypt(ciphertext, "kEy")).toBe(plaintext);
            expectThrown(() -> VigenereCipher.decrypt("", "KÉY"))
                .toThrow(IllegalArgumentException.class);
            expectThrown(() -> VigenereCipher.decrypt("", "KſY"))
                .toThrow(IllegalArgumentException.class);
            expect(VigenereCipher.findKeyLength("AéA😀AЖAéABB", 4)).toBe(2);
            expect(VigenereCipher.findKey("Eé😀Ж", 40)).toBe("A".repeat(40));
            return Verdict.PASS;
        });

        suite.add("cr03AnalysisLimitsAndOrdering", ctx -> {
            String atLimit = "😀".repeat(8192);
            String overLimit = atLimit + "😀";
            expect(VigenereCipher.findKeyLength(atLimit, 40)).toBe(1);
            expectThrown(() -> VigenereCipher.findKeyLength(overLimit, 20))
                .toThrow(IllegalArgumentException.class);
            expectThrown(() -> VigenereCipher.findKeyLength(overLimit, 41))
                .toThrow(IllegalArgumentException.class);
            expect(VigenereCipher.findKey(overLimit, 0)).toBe("");
            expectThrown(() -> VigenereCipher.findKey(overLimit, 1))
                .toThrow(IllegalArgumentException.class);
            expectThrown(() -> VigenereCipher.findKey(overLimit, 41))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        GeneratedClassicalCipherFixtureTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
