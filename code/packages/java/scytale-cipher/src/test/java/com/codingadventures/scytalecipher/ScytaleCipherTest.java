// ============================================================================
// ScytaleCipherTest.java — Unit Tests for ScytaleCipher
// ============================================================================

package com.codingadventures.scytalecipher;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

class ScytaleCipherTest {

    private static IllegalArgumentException expectIllegalArgument(Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (IllegalArgumentException error) {
            return error;
        } catch (Throwable other) {
            throw new BootstrapAssertionError(
                "expected IllegalArgumentException, got " + other.getClass().getName());
        }
        throw new BootstrapAssertionError(
            "expected IllegalArgumentException, but nothing was thrown");
    }

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {
        // =====================================================================
        // 1. encrypt — basic correctness
        // =====================================================================

        suite.add("encryptSimple", ctx -> {
            expect(ScytaleCipher.encrypt("HELLOSPARTANS", 4)).toBe("HORSEST LPA LAN ");
            return Verdict.PASS;
        });

        suite.add("encryptKey2", ctx -> {
            expect(ScytaleCipher.encrypt("ABCDEF", 2)).toBe("ACEBDF");
            return Verdict.PASS;
        });

        suite.add("encryptKey3Even", ctx -> {
            expect(ScytaleCipher.encrypt("ABCDEF", 3)).toBe("ADBECF");
            return Verdict.PASS;
        });

        suite.add("encryptPadsLastRow", ctx -> {
            expect(ScytaleCipher.encrypt("HELLO", 3)).toBe("HLEOL ");
            return Verdict.PASS;
        });

        suite.add("encryptEmptyString", ctx -> {
            expect(ScytaleCipher.encrypt("", 3)).toBe("");
            return Verdict.PASS;
        });

        suite.add("encryptSingleRow", ctx -> {
            expect(ScytaleCipher.encrypt("ABCD", 4)).toBe("ABCD");
            return Verdict.PASS;
        });

        suite.add("encryptPreservesNonAlpha", ctx -> {
            expect(ScytaleCipher.encrypt("ABCCDD", 3)).toBe("ACBDCD");
            return Verdict.PASS;
        });

        // =====================================================================
        // 2. decrypt
        // =====================================================================

        suite.add("decryptSimple", ctx -> {
            expect(ScytaleCipher.decrypt("HORSEST LPA LAN ", 4)).toBe("HELLOSPARTANS");
            return Verdict.PASS;
        });

        suite.add("decryptKey2", ctx -> {
            expect(ScytaleCipher.decrypt("ACEBDF", 2)).toBe("ABCDEF");
            return Verdict.PASS;
        });

        suite.add("decryptKey3", ctx -> {
            expect(ScytaleCipher.decrypt("ADBECF", 3)).toBe("ABCDEF");
            return Verdict.PASS;
        });

        suite.add("decryptStripsPadding", ctx -> {
            expect(ScytaleCipher.decrypt("HLEOL ", 3)).toBe("HELLO");
            return Verdict.PASS;
        });

        suite.add("decryptEmptyString", ctx -> {
            expect(ScytaleCipher.decrypt("", 4)).toBe("");
            return Verdict.PASS;
        });

        suite.add("portableScalarRaggedAndPaddingVectorsMatch", ctx -> {
            expect(ScytaleCipher.encrypt("A😀Bé", 3)).toBe("Aé😀 B ");
            expect(ScytaleCipher.decrypt("Aé😀 B ", 3)).toBe("A😀Bé");
            expect(ScytaleCipher.encrypt("Ae\u0301B", 3)).toBe("ABe \u0301 ");
            expect(ScytaleCipher.decrypt("ABe \u0301 ", 3)).toBe("Ae\u0301B");
            expect(ScytaleCipher.decrypt("ABCDEF", 4)).toBe("ACEFBD");
            expect(ScytaleCipher.decrypt("A\tB ", 2)).toBe("AB\t");
            expect(ScytaleCipher.decrypt("A\u00a0\t \n ", 3)).toBe("A\t\n\u00a0");
            return Verdict.PASS;
        });

        // =====================================================================
        // 3. roundtrip
        // =====================================================================

        suite.add("roundtripNoSpecialChars", ctx -> {
            String[] texts = { "HELLOSPARTANS", "ABCDEFGHIJKLMNOP", "ATTACKATDAWN" };
            int[] keys = { 2, 3, 4, 5 };
            for (String text : texts) {
                for (int key : keys) {
                    if (key <= text.length()) {
                        String actual = ScytaleCipher.decrypt(ScytaleCipher.encrypt(text, key), key);
                        assertTrue(text.equals(actual),
                            "Roundtrip failed: text='" + text + "', key=" + key + ", got='" + actual + "'");
                    }
                }
            }
            return Verdict.PASS;
        });

        suite.add("roundtripWithSpacesInPlaintext", ctx -> {
            String text = "HELLO WORLD";
            expect(ScytaleCipher.decrypt(ScytaleCipher.encrypt(text, 4), 4)).toBe(text);
            return Verdict.PASS;
        });

        // =====================================================================
        // 4. Input validation
        // =====================================================================

        suite.add("encryptRejectsKey1", ctx -> {
            expectThrown(() -> ScytaleCipher.encrypt("HELLO", 1))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("encryptRejectsKey0", ctx -> {
            expectThrown(() -> ScytaleCipher.encrypt("HELLO", 0))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("encryptRejectsNegativeKey", ctx -> {
            expectThrown(() -> ScytaleCipher.encrypt("HELLO", -1))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("encryptRejectsKeyExceedingLength", ctx -> {
            expectThrown(() -> ScytaleCipher.encrypt("HI", 5))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("decryptRejectsKey1", ctx -> {
            expectThrown(() -> ScytaleCipher.decrypt("KHOOR", 1))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        // =====================================================================
        // 5. bruteForce
        // =====================================================================

        suite.add("bruteForceTooShortReturnsEmpty", ctx -> {
            expect(ScytaleCipher.bruteForce("HI").size()).toBe(0);
            expect(ScytaleCipher.bruteForce("HEL").size()).toBe(0);
            return Verdict.PASS;
        });

        suite.add("bruteForceReturnsCorrectKeys", ctx -> {
            List<ScytaleCipher.BruteForceResult> results = ScytaleCipher.bruteForce("ACEBDF");
            expect(results.get(0).key).toBe(2);
            expect(results.get(1).key).toBe(3);
            return Verdict.PASS;
        });

        suite.add("bruteForceContainsCorrectDecryption", ctx -> {
            String ciphertext = ScytaleCipher.encrypt("HELLOSPARTANS", 4);
            List<ScytaleCipher.BruteForceResult> results = ScytaleCipher.bruteForce(ciphertext);
            boolean found = results.stream().anyMatch(r -> r.key == 4 && r.text.equals("HELLOSPARTANS"));
            assertTrue(found, "brute force should find key=4 -> HELLOSPARTANS");
            return Verdict.PASS;
        });

        suite.add("bruteForceRejectsOversizedScalarInput", ctx -> {
            String oversized = "A".repeat(ScytaleCipher.MAX_BRUTE_FORCE_TEXT_LENGTH + 1);
            IllegalArgumentException error = expectIllegalArgument(
                () -> ScytaleCipher.bruteForce(oversized));
            expect(error.getMessage()).toBe("scytale-brute-force-limit");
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
