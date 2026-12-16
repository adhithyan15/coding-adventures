// ============================================================================
// VigenereCipherTest.kt — Unit Tests for VigenereCipher
// ============================================================================

package com.codingadventures.vigenerecipher

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()
    registerGeneratedClassicalCipherFixtureCases(suite)

    // =========================================================================
    // 1. encrypt — known test vectors
    // =========================================================================

    suite.add("encryptClassicLemon") {
        // Cross-language test vector from the Python/Java implementations
        expect(VigenereCipher.encrypt("ATTACKATDAWN", "LEMON")).toBe("LXFOPVEFRNHR")
        Verdict.Pass
    }

    suite.add("encryptMixedCase") {
        // Key is case-insensitive; output preserves input case
        expect(VigenereCipher.encrypt("Hello, World!", "key")).toBe("Rijvs, Uyvjn!")
        Verdict.Pass
    }

    suite.add("encryptKeyRepeats") {
        // Key "AB" means alternating shifts 0 and 1
        // A+0=A, B+1=C, C+0=C, D+1=E, F+0=F
        expect(VigenereCipher.encrypt("ABCDF", "AB")).toBe("ACCEF")
        // A+0=A, B+1=C, C+0=C, D+1=E, E+0=E
        expect(VigenereCipher.encrypt("ABCDE", "AB")).toBe("ACCEE")
        Verdict.Pass
    }

    suite.add("encryptNonAlphaPassesThrough") {
        expect(VigenereCipher.encrypt("Hello, World!", "key")).toBe("Rijvs, Uyvjn!")
        Verdict.Pass
    }

    suite.add("encryptNonAlphaDoesNotAdvanceKey") {
        // "A B" with key "B": 'A' shifted by B(1) → B, ' ' passes through,
        // 'B' also shifted by B(1) → C (key length=1, every letter shifts by 1)
        expect(VigenereCipher.encrypt("A B", "B")).toBe("B C")
        Verdict.Pass
    }

    suite.add("encryptEmptyString") {
        expect(VigenereCipher.encrypt("", "KEY")).toBe("")
        Verdict.Pass
    }

    suite.add("encryptKeyLongerThanText") {
        // Only the first key letters are used
        expect(VigenereCipher.encrypt("A", "LEMON")).toBe("L")  // A+L=L
        Verdict.Pass
    }

    // =========================================================================
    // 2. decrypt — known test vectors
    // =========================================================================

    suite.add("decryptClassicLemon") {
        expect(VigenereCipher.decrypt("LXFOPVEFRNHR", "LEMON")).toBe("ATTACKATDAWN")
        Verdict.Pass
    }

    suite.add("decryptMixedCase") {
        expect(VigenereCipher.decrypt("Rijvs, Uyvjn!", "key")).toBe("Hello, World!")
        Verdict.Pass
    }

    suite.add("decryptEmptyString") {
        expect(VigenereCipher.decrypt("", "KEY")).toBe("")
        Verdict.Pass
    }

    // =========================================================================
    // 3. roundtrip
    // =========================================================================

    suite.add("roundtripVariousKeys") {
        val texts = listOf(
            "ATTACKATDAWN", "Hello, World!", "The quick brown fox jumps over the lazy dog.",
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        )
        val keys = listOf("KEY", "LEMON", "A", "SECRETKEY")
        for (text in texts) {
            for (key in keys) {
                expect(VigenereCipher.decrypt(VigenereCipher.encrypt(text, key), key)).toBe(text)
            }
        }
        Verdict.Pass
    }

    suite.add("roundtripSingleCharKey") {
        // Single-char key is equivalent to a Caesar cipher
        val text = "Hello World"
        expect(VigenereCipher.decrypt(VigenereCipher.encrypt(text, "C"), "C")).toBe(text)
        Verdict.Pass
    }

    // =========================================================================
    // 4. Input validation
    // =========================================================================

    suite.add("encryptRejectsEmptyKey") {
        expectThrown { VigenereCipher.encrypt("Hello", "") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("encryptRejectsNonAlphaKey") {
        expectThrown { VigenereCipher.encrypt("Hello", "KEY1") }.toThrow<IllegalArgumentException>()
        expectThrown { VigenereCipher.encrypt("Hello", "KE Y") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("decryptRejectsEmptyKey") {
        expectThrown { VigenereCipher.decrypt("HELLO", "") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    // =========================================================================
    // 5. findKeyLength
    // =========================================================================

    suite.add("findKeyLengthForLongText") {
        // Use 300+ chars of natural English prose for reliable IC analysis
        val plaintext =
            "THE ART OF ENCIPHERING AND DECIPHERING MESSAGES HAS A LONG AND STORIED " +
            "HISTORY STRETCHING BACK TO ANCIENT TIMES. THE SPARTANS USED THE SCYTALE, " +
            "JULIUS CAESAR USED A SIMPLE SHIFT CIPHER, AND DURING THE RENAISSANCE THE " +
            "VIGENERE CIPHER WAS CONSIDERED UNBREAKABLE FOR NEARLY THREE HUNDRED YEARS."
        val ciphertext = VigenereCipher.encrypt(plaintext, "LEMON")
        val keyLen = VigenereCipher.findKeyLength(ciphertext)
        expect(keyLen).toBe(5)
        Verdict.Pass
    }

    suite.add("findKeyLengthKey3") {
        val plaintext =
            "THE HISTORY OF CRYPTOGRAPHY IS THE HISTORY OF ATTEMPTS TO COMMUNICATE " +
            "PRIVATELY IN THE PRESENCE OF ADVERSARIES. SINCE THE EARLIEST RECORDED " +
            "HISTORY MILITARY COMMANDERS AND DIPLOMATS HAVE USED SECRET CODES TO " +
            "PROTECT SENSITIVE INFORMATION FROM ENEMIES AND RIVALS WHO MIGHT INTERCEPT."
        val ciphertext = VigenereCipher.encrypt(plaintext, "KEY")
        val keyLen = VigenereCipher.findKeyLength(ciphertext)
        expect(keyLen).toBe(3)
        Verdict.Pass
    }

    // =========================================================================
    // 6. findKey
    // =========================================================================

    suite.add("findKeyForLongTextLemon") {
        val plaintext =
            "THE ART OF ENCIPHERING AND DECIPHERING MESSAGES HAS A LONG AND STORIED " +
            "HISTORY STRETCHING BACK TO ANCIENT TIMES. THE SPARTANS USED THE SCYTALE, " +
            "JULIUS CAESAR USED A SIMPLE SHIFT CIPHER, AND DURING THE RENAISSANCE THE " +
            "VIGENERE CIPHER WAS CONSIDERED UNBREAKABLE FOR NEARLY THREE HUNDRED YEARS."
        val ciphertext = VigenereCipher.encrypt(plaintext, "LEMON")
        val recoveredKey = VigenereCipher.findKey(ciphertext, 5)
        expect(recoveredKey).toBe("LEMON")
        Verdict.Pass
    }

    suite.add("findKeyForKey3") {
        val plaintext =
            "THE HISTORY OF CRYPTOGRAPHY IS THE HISTORY OF ATTEMPTS TO COMMUNICATE " +
            "PRIVATELY IN THE PRESENCE OF ADVERSARIES. SINCE THE EARLIEST RECORDED " +
            "HISTORY MILITARY COMMANDERS AND DIPLOMATS HAVE USED SECRET CODES TO " +
            "PROTECT SENSITIVE INFORMATION FROM ENEMIES AND RIVALS WHO MIGHT INTERCEPT."
        val ciphertext = VigenereCipher.encrypt(plaintext, "KEY")
        val recoveredKey = VigenereCipher.findKey(ciphertext, 3)
        expect(recoveredKey).toBe("KEY")
        Verdict.Pass
    }

    // =========================================================================
    // 7. breakCipher — full automatic attack
    // =========================================================================

    suite.add("breakCipherEndToEnd") {
        val plaintext =
            "THE ART OF ENCIPHERING AND DECIPHERING MESSAGES HAS A LONG AND STORIED " +
            "HISTORY STRETCHING BACK TO ANCIENT TIMES. THE SPARTANS USED THE SCYTALE, " +
            "JULIUS CAESAR USED A SIMPLE SHIFT CIPHER, AND DURING THE RENAISSANCE THE " +
            "VIGENERE CIPHER WAS CONSIDERED UNBREAKABLE FOR NEARLY THREE HUNDRED YEARS. " +
            "CHARLES BABBAGE BROKE THE CIPHER IN THE EIGHTEEN FIFTIES USING THE INDEX."
        val ciphertext = VigenereCipher.encrypt(plaintext, "LEMON")
        val result = VigenereCipher.breakCipher(ciphertext)
        expect(result.key).toBe("LEMON")
        expect(result.plaintext).toBe(plaintext)
        Verdict.Pass
    }

    // =========================================================================
    // 8. ENGLISH_FREQUENCIES
    // =========================================================================

    suite.add("englishFrequenciesLength") {
        expect(VigenereCipher.ENGLISH_FREQUENCIES.size).toBe(26)
        Verdict.Pass
    }

    suite.add("englishFrequenciesSumToOne") {
        val sum = VigenereCipher.ENGLISH_FREQUENCIES.sum()
        expect(sum).toBeCloseTo(1.0, 3)
        Verdict.Pass
    }

    // =========================================================================
    // 9. BreakResult data class
    // =========================================================================

    suite.add("breakResultDataClass") {
        val r = VigenereCipher.BreakResult("LEMON", "ATTACKATDAWN")
        expect(r.key).toBe("LEMON")
        expect(r.plaintext).toBe("ATTACKATDAWN")
        // Data class equality
        val r2 = VigenereCipher.BreakResult("LEMON", "ATTACKATDAWN")
        expect(r2 == r).toBeTrue()
        Verdict.Pass
    }

    suite.add("breakResultToString") {
        val r = VigenereCipher.BreakResult("KEY", "HELLO")
        val s = r.toString()
        expect(s.contains("KEY")).toBeTrue()
        expect(s.contains("HELLO")).toBeTrue()
        Verdict.Pass
    }

    suite.add("cr03AsciiAndExactKeyLength") {
        val plaintext = "Hello, 😀Wörld!"
        val ciphertext = "Rijvs, 😀Uöbpb!"
        expect(VigenereCipher.encrypt(plaintext, "kEy")).toBe(ciphertext)
        expect(VigenereCipher.decrypt(ciphertext, "kEy")).toBe(plaintext)
        expectThrown { VigenereCipher.decrypt("", "KÉY") }.toThrow<IllegalArgumentException>()
        expectThrown { VigenereCipher.decrypt("", "KſY") }.toThrow<IllegalArgumentException>()
        expect(VigenereCipher.findKeyLength("AéA😀AЖAéABB", 4)).toBe(2)
        expect(VigenereCipher.findKey("Eé😀Ж", 40)).toBe("A".repeat(40))
        Verdict.Pass
    }

    suite.add("cr03AnalysisLimitsAndOrdering") {
        val atLimit = "😀".repeat(8192)
        val overLimit = atLimit + "😀"
        expect(VigenereCipher.findKeyLength(atLimit, 40)).toBe(1)
        expectThrown { VigenereCipher.findKeyLength(overLimit, 20) }.toThrow<IllegalArgumentException>()
        expectThrown { VigenereCipher.findKeyLength(overLimit, 41) }.toThrow<IllegalArgumentException>()
        expect(VigenereCipher.findKey(overLimit, 0)).toBe("")
        expectThrown { VigenereCipher.findKey(overLimit, 1) }.toThrow<IllegalArgumentException>()
        expectThrown { VigenereCipher.findKey(overLimit, 41) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
