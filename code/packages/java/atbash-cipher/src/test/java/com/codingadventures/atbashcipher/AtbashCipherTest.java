// ============================================================================
// AtbashCipherTest.java — Unit Tests for AtbashCipher
// ============================================================================

package com.codingadventures.atbashcipher;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

class AtbashCipherTest {
    static void register(Suite suite) {
        // =========================================================================
        // 1. encrypt — basic correctness
        // =========================================================================

        suite.add("encryptSingleUppercaseLetter", ctx -> {
            expect(AtbashCipher.encrypt("A")).toBe("Z");
            expect(AtbashCipher.encrypt("Z")).toBe("A");
            expect(AtbashCipher.encrypt("M")).toBe("N");
            expect(AtbashCipher.encrypt("N")).toBe("M");
            return Verdict.PASS;
        });

        suite.add("encryptSingleLowercaseLetter", ctx -> {
            expect(AtbashCipher.encrypt("a")).toBe("z");
            expect(AtbashCipher.encrypt("z")).toBe("a");
            expect(AtbashCipher.encrypt("m")).toBe("n");
            expect(AtbashCipher.encrypt("n")).toBe("m");
            return Verdict.PASS;
        });

        suite.add("encryptFullUppercaseAlphabet", ctx -> {
            expect(AtbashCipher.encrypt("ABCDEFGHIJKLMNOPQRSTUVWXYZ")).toBe("ZYXWVUTSRQPONMLKJIHGFEDCBA");
            return Verdict.PASS;
        });

        suite.add("encryptFullLowercaseAlphabet", ctx -> {
            expect(AtbashCipher.encrypt("abcdefghijklmnopqrstuvwxyz")).toBe("zyxwvutsrqponmlkjihgfedcba");
            return Verdict.PASS;
        });

        suite.add("encryptPreservesCase", ctx -> {
            expect(AtbashCipher.encrypt("Hello")).toBe("Svool");
            expect(AtbashCipher.encrypt("HELLO")).toBe("SVOOL");
            expect(AtbashCipher.encrypt("hello")).toBe("svool");
            return Verdict.PASS;
        });

        suite.add("encryptHelloWorld", ctx -> {
            expect(AtbashCipher.encrypt("Hello, World!")).toBe("Svool, Dliow!");
            return Verdict.PASS;
        });

        suite.add("encryptPassesThroughNonAlpha", ctx -> {
            expect(AtbashCipher.encrypt("123")).toBe("123");
            expect(AtbashCipher.encrypt("!@#")).toBe("!@#");
            expect(AtbashCipher.encrypt(" ")).toBe(" ");
            expect(AtbashCipher.encrypt("Z1Y2")).toBe("A1B2");
            return Verdict.PASS;
        });

        suite.add("encryptEmptyString", ctx -> {
            expect(AtbashCipher.encrypt("")).toBe("");
            return Verdict.PASS;
        });

        suite.add("encryptMixedContent", ctx -> {
            // "Attack at Dawn":
            //   A→Z t→g t→g a→z c→x k→p ' ' a→z t→g ' ' D→W a→z w→d n→m
            expect(AtbashCipher.encrypt("Attack at Dawn")).toBe("Zggzxp zg Wzdm");
            return Verdict.PASS;
        });

        // =========================================================================
        // 2. decrypt — same as encrypt (self-inverse)
        // =========================================================================

        suite.add("decryptIsEncrypt", ctx -> {
            String[] testCases = {
                "Hello, World!", "ABCXYZ", "The quick brown fox", "", "123!@#", "Svool"
            };
            for (String text : testCases) {
                expect(AtbashCipher.decrypt(text)).toBe(AtbashCipher.encrypt(text));
            }
            return Verdict.PASS;
        });

        suite.add("decryptInvertsEncrypt", ctx -> {
            String[] plaintexts = {
                "Hello, World!", "ATTACK AT DAWN", "The quick brown fox jumps over the lazy dog",
                "abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ", "Mixed CASE text!"
            };
            for (String plaintext : plaintexts) {
                String roundtrip = AtbashCipher.decrypt(AtbashCipher.encrypt(plaintext));
                expect(roundtrip).toBe(plaintext);
            }
            return Verdict.PASS;
        });

        suite.add("decryptEmptyString", ctx -> {
            expect(AtbashCipher.decrypt("")).toBe("");
            return Verdict.PASS;
        });

        // =========================================================================
        // 3. Self-inverse property
        // =========================================================================

        suite.add("selfInverseForEveryLetter", ctx -> {
            // Applying Atbash twice to any single letter returns the original
            for (char c = 'A'; c <= 'Z'; c++) {
                String s = String.valueOf(c);
                expect(AtbashCipher.encrypt(AtbashCipher.encrypt(s))).toBe(s);
            }
            for (char c = 'a'; c <= 'z'; c++) {
                String s = String.valueOf(c);
                expect(AtbashCipher.encrypt(AtbashCipher.encrypt(s))).toBe(s);
            }
            return Verdict.PASS;
        });

        suite.add("selfInverseForSentence", ctx -> {
            String original = "The quick brown fox jumps over the lazy dog.";
            expect(AtbashCipher.encrypt(AtbashCipher.encrypt(original))).toBe(original);
            return Verdict.PASS;
        });

        // =========================================================================
        // 4. Known test vectors (cross-language parity)
        // =========================================================================

        suite.add("knownVectorAttack", ctx -> {
            // "ATTACK" → each letter mirrored
            // A→Z, T→G, T→G, A→Z, C→X, K→P
            expect(AtbashCipher.encrypt("ATTACK")).toBe("ZGGZXP");
            return Verdict.PASS;
        });

        suite.add("knownVectorHello", ctx -> {
            // H→S, E→V, L→O, L→O, O→L
            expect(AtbashCipher.encrypt("HELLO")).toBe("SVOOL");
            return Verdict.PASS;
        });

        suite.add("knownVectorMirrorPairs", ctx -> {
            expect(AtbashCipher.encrypt("ZYXCBA")).toBe("ABCXYZ");
            expect(AtbashCipher.encrypt("ABCXYZ")).toBe("ZYXCBA");
            return Verdict.PASS;
        });

        // =========================================================================
        // 5. Unicode / non-ASCII pass-through
        // =========================================================================

        suite.add("nonAsciiPassesThrough", ctx -> {
            // Characters outside A-Z a-z pass through unchanged
            // "Xzuv" → X→C, z→a, u→f, v→e → "Cafe"
            expect(AtbashCipher.encrypt("Xzuv")).toBe("Cafe");
            expect(AtbashCipher.encrypt("Hello World")).toBe("Svool Dliow");
            // Digits and punctuation pass through
            expect(AtbashCipher.encrypt("X1u2")).toBe("C1f2");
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
