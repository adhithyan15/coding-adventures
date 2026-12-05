// ============================================================================
// CaesarCipherTest.kt — Unit Tests for CaesarCipher
// ============================================================================

package com.codingadventures.caesarcipher

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.math.abs
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = CaesarCipherTest()

    add(suite, "encryptShift0IsIdentity", t::encryptShift0IsIdentity)
    add(suite, "encryptShift1Wrap", t::encryptShift1Wrap)
    add(suite, "encryptShift3Classic", t::encryptShift3Classic)
    add(suite, "encryptShift13Rot13", t::encryptShift13Rot13)
    add(suite, "encryptShift25", t::encryptShift25)
    add(suite, "encryptPreservesCase", t::encryptPreservesCase)
    add(suite, "encryptNonAlphaPassesThrough", t::encryptNonAlphaPassesThrough)
    add(suite, "encryptEmptyString", t::encryptEmptyString)

    add(suite, "encryptShift26IsIdentity", t::encryptShift26IsIdentity)
    add(suite, "encryptNegativeShift", t::encryptNegativeShift)
    add(suite, "encryptLargePositiveShift", t::encryptLargePositiveShift)

    add(suite, "decryptShift3", t::decryptShift3)
    add(suite, "decryptRoundtrip", t::decryptRoundtrip)

    add(suite, "rot13Basic", t::rot13Basic)
    add(suite, "rot13SelfInverse", t::rot13SelfInverse)
    add(suite, "rot13NonAlphaUnchanged", t::rot13NonAlphaUnchanged)

    add(suite, "bruteForceReturns25Results", t::bruteForceReturns25Results)
    add(suite, "bruteForceShiftsAre1Through25", t::bruteForceShiftsAre1Through25)
    add(suite, "bruteForceContainsCorrectDecryption", t::bruteForceContainsCorrectDecryption)
    add(suite, "bruteForceEmptyString", t::bruteForceEmptyString)

    add(suite, "frequencyAnalysisEmptyString", t::frequencyAnalysisEmptyString)
    add(suite, "frequencyAnalysisLongEnglishText", t::frequencyAnalysisLongEnglishText)
    add(suite, "frequencyAnalysisShift3", t::frequencyAnalysisShift3)

    add(suite, "englishFrequenciesLength", t::englishFrequenciesLength)
    add(suite, "englishFrequenciesSumToOne", t::englishFrequenciesSumToOne)
    add(suite, "eIsTheMostCommonLetter", t::eIsTheMostCommonLetter)

    add(suite, "decryptIntMinValueIsCorrect", t::decryptIntMinValueIsCorrect)
    add(suite, "decryptInvertsEncryptAtIntExtremes", t::decryptInvertsEncryptAtIntExtremes)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class CaesarCipherTest {

    // =========================================================================
    // 1. encrypt — basic correctness
    // =========================================================================

    fun encryptShift0IsIdentity() {
        expect(CaesarCipher.encrypt("Hello", 0)).toBe("Hello")
        expect(CaesarCipher.encrypt("ABCXYZ", 0)).toBe("ABCXYZ")
    }

    fun encryptShift1Wrap() {
        expect(CaesarCipher.encrypt("A", 1)).toBe("B")
        expect(CaesarCipher.encrypt("Z", 1)).toBe("A") // wraps
    }

    fun encryptShift3Classic() {
        expect(CaesarCipher.encrypt("HELLO", 3)).toBe("KHOOR")
        expect(CaesarCipher.encrypt("Hello, World!", 3)).toBe("Khoor, Zruog!")
    }

    fun encryptShift13Rot13() =
        expect(CaesarCipher.encrypt("HELLO", 13)).toBe("URYYB")

    fun encryptShift25() {
        expect(CaesarCipher.encrypt("A", 25)).toBe("Z")
        expect(CaesarCipher.encrypt("BCDEF", 25)).toBe("ABCDE")
    }

    fun encryptPreservesCase() {
        expect(CaesarCipher.encrypt("Hello", 3)).toBe("Khoor")
        expect(CaesarCipher.encrypt("HELLO", 3)).toBe("KHOOR")
        expect(CaesarCipher.encrypt("hello", 3)).toBe("khoor")
    }

    fun encryptNonAlphaPassesThrough() {
        expect(CaesarCipher.encrypt("Hello, World!", 3)).toBe("Khoor, Zruog!")
        expect(CaesarCipher.encrypt("123 !@#", 7)).toBe("123 !@#")
    }

    fun encryptEmptyString() = expect(CaesarCipher.encrypt("", 5)).toBe("")

    // =========================================================================
    // 2. shift arithmetic — mod 26 and negatives
    // =========================================================================

    fun encryptShift26IsIdentity() {
        expect(CaesarCipher.encrypt("HELLO", 26)).toBe("HELLO")
        expect(CaesarCipher.encrypt("HELLO", 52)).toBe("HELLO")
    }

    fun encryptNegativeShift() =
        expect(CaesarCipher.encrypt("KHOOR", -3)).toBe("HELLO")

    fun encryptLargePositiveShift() =
        expect(CaesarCipher.encrypt("HELLO", 29)).toBe(CaesarCipher.encrypt("HELLO", 3))

    // =========================================================================
    // 3. decrypt
    // =========================================================================

    fun decryptShift3() {
        expect(CaesarCipher.decrypt("KHOOR", 3)).toBe("HELLO")
        expect(CaesarCipher.decrypt("Khoor, Zruog!", 3)).toBe("Hello, World!")
    }

    fun decryptRoundtrip() {
        val texts = listOf("Hello, World!", "ATTACK AT DAWN", "The quick brown fox.", "")
        val shifts = listOf(1, 3, 13, 25)
        for (text in texts) {
            for (shift in shifts) {
                expect(CaesarCipher.decrypt(CaesarCipher.encrypt(text, shift), shift)).toBe(text)
            }
        }
    }

    // =========================================================================
    // 4. ROT13
    // =========================================================================

    fun rot13Basic() {
        expect(CaesarCipher.rot13("HELLO")).toBe("URYYB")
        expect(CaesarCipher.rot13("URYYB")).toBe("HELLO")
    }

    fun rot13SelfInverse() {
        listOf("Hello, World!", "Why did the chicken cross the road?", "ABCxyz")
            .forEach { text ->
                expect(CaesarCipher.rot13(CaesarCipher.rot13(text))).toBe(text)
            }
    }

    fun rot13NonAlphaUnchanged() =
        expect(CaesarCipher.rot13("Hello, World!")).toBe("Uryyb, Jbeyq!")

    // =========================================================================
    // 5. bruteForce
    // =========================================================================

    fun bruteForceReturns25Results() =
        expect(CaesarCipher.bruteForce("KHOOR").size).toBe(25)

    fun bruteForceShiftsAre1Through25() {
        CaesarCipher.bruteForce("KHOOR").forEachIndexed { i, r ->
            expect(r.shift).toBe(i + 1)
        }
    }

    fun bruteForceContainsCorrectDecryption() {
        val results = CaesarCipher.bruteForce("KHOOR")
        expect(results.any { it.shift == 3 && it.text == "HELLO" }).toBeTrue()
    }

    fun bruteForceEmptyString() {
        val results = CaesarCipher.bruteForce("")
        expect(results.size).toBe(25)
        expect(results.all { it.text == "" }).toBeTrue()
    }

    // =========================================================================
    // 6. frequencyAnalysis
    // =========================================================================

    fun frequencyAnalysisEmptyString() {
        val result = CaesarCipher.frequencyAnalysis("")
        expect(result.shift).toBe(0)
        expect(result.text).toBe("")
    }

    fun frequencyAnalysisLongEnglishText() {
        val plaintext = "The quick brown fox jumps over the lazy dog. " +
            "Pack my box with five dozen liquor jugs. " +
            "How vexingly quick daft zebras jump."
        val ciphertext = CaesarCipher.encrypt(plaintext, 13)
        val result = CaesarCipher.frequencyAnalysis(ciphertext)
        expect(result.shift).toBe(13)
        expect(result.text).toBe(plaintext)
    }

    fun frequencyAnalysisShift3() {
        val plaintext = "In the beginning God created the heavens and the earth. " +
            "The earth was without form and void and darkness was over the face of the deep."
        val ciphertext = CaesarCipher.encrypt(plaintext, 3)
        val result = CaesarCipher.frequencyAnalysis(ciphertext)
        expect(result.shift).toBe(3)
    }

    // =========================================================================
    // 7. ENGLISH_FREQUENCIES constant
    // =========================================================================

    fun englishFrequenciesLength() =
        expect(CaesarCipher.ENGLISH_FREQUENCIES.size).toBe(26)

    fun englishFrequenciesSumToOne() {
        val sum = CaesarCipher.ENGLISH_FREQUENCIES.sum()
        expect(sum.isFinite()).toBeTrue()
        expect(abs(sum - 1.0)).toBeLessThanOrEqual(0.001)
    }

    fun eIsTheMostCommonLetter() {
        val eFreq = CaesarCipher.ENGLISH_FREQUENCIES[4] // 'E'
        for (i in 0 until 26) {
            if (i != 4) {
                expect(eFreq >= CaesarCipher.ENGLISH_FREQUENCIES[i]).toBeTrue()
            }
        }
    }

    // SEC-010: decrypt used to be encrypt(text, -shift). In Kotlin, -Int.MIN_VALUE
    // silently wraps back to Int.MIN_VALUE, and encrypt then reduces that to
    // (-2^31 mod 26) = 2: a forward shift of 2 where a backward shift of 2 was
    // needed. Wrong plaintext, no exception.
    //
    // By hand: 2^31 mod 26 = 24, so MIN_VALUE is congruent to +2; undoing it
    // shifts by -2, and "ABC" becomes "YZA".
    fun decryptIntMinValueIsCorrect() {
        expect(CaesarCipher.decrypt("ABC", Int.MIN_VALUE)).toBe("YZA")
        expect(CaesarCipher.decrypt("abc", Int.MIN_VALUE)).toBe("yza")
    }

    fun decryptInvertsEncryptAtIntExtremes() {
        val text = "Hello, World! xyz XYZ"
        for (shift in listOf(Int.MIN_VALUE, Int.MIN_VALUE + 1, -1, 0, 25, 26, Int.MAX_VALUE)) {
            expect(CaesarCipher.decrypt(CaesarCipher.encrypt(text, shift), shift)).toBe(text)
        }
    }
}
