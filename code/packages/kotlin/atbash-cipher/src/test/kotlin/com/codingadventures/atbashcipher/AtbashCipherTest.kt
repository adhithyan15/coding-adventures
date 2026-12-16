// ============================================================================
// AtbashCipherTest.kt — Unit Tests for AtbashCipher
// ============================================================================

package com.codingadventures.atbashcipher

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()
    registerGeneratedClassicalCipherFixtureCases(suite)

    // =========================================================================
    // 1. encrypt — basic correctness
    // =========================================================================

    suite.add("encryptSingleUpperA") {
        expect(AtbashCipher.encrypt("A")).toBe("Z")
        Verdict.Pass
    }

    suite.add("encryptSingleUpperZ") {
        expect(AtbashCipher.encrypt("Z")).toBe("A")
        Verdict.Pass
    }

    suite.add("encryptSingleUpperM") {
        expect(AtbashCipher.encrypt("M")).toBe("N")
        Verdict.Pass
    }

    suite.add("encryptSingleUpperN") {
        expect(AtbashCipher.encrypt("N")).toBe("M")
        Verdict.Pass
    }

    suite.add("encryptSingleLowerA") {
        expect(AtbashCipher.encrypt("a")).toBe("z")
        Verdict.Pass
    }

    suite.add("encryptSingleLowerZ") {
        expect(AtbashCipher.encrypt("z")).toBe("a")
        Verdict.Pass
    }

    suite.add("encryptSingleLowerM") {
        expect(AtbashCipher.encrypt("m")).toBe("n")
        Verdict.Pass
    }

    suite.add("encryptSingleLowerN") {
        expect(AtbashCipher.encrypt("n")).toBe("m")
        Verdict.Pass
    }

    suite.add("encryptFullUppercaseAlphabet") {
        expect(AtbashCipher.encrypt("ABCDEFGHIJKLMNOPQRSTUVWXYZ")).toBe("ZYXWVUTSRQPONMLKJIHGFEDCBA")
        Verdict.Pass
    }

    suite.add("encryptFullLowercaseAlphabet") {
        expect(AtbashCipher.encrypt("abcdefghijklmnopqrstuvwxyz")).toBe("zyxwvutsrqponmlkjihgfedcba")
        Verdict.Pass
    }

    suite.add("encryptPreservesCase") {
        expect(AtbashCipher.encrypt("Hello")).toBe("Svool")
        expect(AtbashCipher.encrypt("HELLO")).toBe("SVOOL")
        expect(AtbashCipher.encrypt("hello")).toBe("svool")
        Verdict.Pass
    }

    suite.add("encryptHelloWorld") {
        expect(AtbashCipher.encrypt("Hello, World!")).toBe("Svool, Dliow!")
        Verdict.Pass
    }

    suite.add("encryptPassesThroughNonAlpha") {
        expect(AtbashCipher.encrypt("123")).toBe("123")
        expect(AtbashCipher.encrypt("!@#")).toBe("!@#")
        expect(AtbashCipher.encrypt(" ")).toBe(" ")
        expect(AtbashCipher.encrypt("Z1Y2")).toBe("A1B2")
        Verdict.Pass
    }

    suite.add("encryptEmptyString") {
        expect(AtbashCipher.encrypt("")).toBe("")
        Verdict.Pass
    }

    suite.add("encryptMixedContent") {
        // A→Z t→g t→g a→z c→x k→p ' ' a→z t→g ' ' D→W a→z w→d n→m
        expect(AtbashCipher.encrypt("Attack at Dawn")).toBe("Zggzxp zg Wzdm")
        Verdict.Pass
    }

    // =========================================================================
    // 2. decrypt — same as encrypt (self-inverse)
    // =========================================================================

    suite.add("decryptIsEncrypt") {
        listOf("Hello, World!", "ABCXYZ", "The quick brown fox", "", "123!@#", "Svool")
            .forEach { text ->
                expect(AtbashCipher.decrypt(text)).toBe(AtbashCipher.encrypt(text))
            }
        Verdict.Pass
    }

    suite.add("decryptInvertsEncrypt") {
        listOf(
            "Hello, World!", "ATTACK AT DAWN",
            "The quick brown fox jumps over the lazy dog",
            "abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            "Mixed CASE text!"
        ).forEach { plaintext ->
            expect(AtbashCipher.decrypt(AtbashCipher.encrypt(plaintext))).toBe(plaintext)
        }
        Verdict.Pass
    }

    suite.add("decryptEmptyString") {
        expect(AtbashCipher.decrypt("")).toBe("")
        Verdict.Pass
    }

    // =========================================================================
    // 3. Self-inverse property
    // =========================================================================

    suite.add("selfInverseForEveryLetter") {
        for (c in 'A'..'Z') {
            val s = c.toString()
            expect(AtbashCipher.encrypt(AtbashCipher.encrypt(s))).toBe(s)
        }
        for (c in 'a'..'z') {
            val s = c.toString()
            expect(AtbashCipher.encrypt(AtbashCipher.encrypt(s))).toBe(s)
        }
        Verdict.Pass
    }

    suite.add("selfInverseForSentence") {
        val original = "The quick brown fox jumps over the lazy dog."
        expect(AtbashCipher.encrypt(AtbashCipher.encrypt(original))).toBe(original)
        Verdict.Pass
    }

    // =========================================================================
    // 4. Known test vectors (cross-language parity)
    // =========================================================================

    suite.add("knownVectorAttack") {
        expect(AtbashCipher.encrypt("ATTACK")).toBe("ZGGZXP")
        Verdict.Pass
    }

    suite.add("knownVectorHello") {
        expect(AtbashCipher.encrypt("HELLO")).toBe("SVOOL")
        Verdict.Pass
    }

    suite.add("knownVectorMirrorPairs") {
        expect(AtbashCipher.encrypt("ZYXCBA")).toBe("ABCXYZ")
        expect(AtbashCipher.encrypt("ABCXYZ")).toBe("ZYXCBA")
        Verdict.Pass
    }

    // =========================================================================
    // 5. Non-ASCII pass-through
    // =========================================================================

    suite.add("nonAsciiPassesThrough") {
        // "Xzuv" → X→C, z→a, u→f, v→e → "Cafe"
        expect(AtbashCipher.encrypt("Xzuv")).toBe("Cafe")
        expect(AtbashCipher.encrypt("Hello World")).toBe("Svool Dliow")
        expect(AtbashCipher.encrypt("X1u2")).toBe("C1f2")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
