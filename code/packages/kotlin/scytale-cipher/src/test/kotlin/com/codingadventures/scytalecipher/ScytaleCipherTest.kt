// ============================================================================
// ScytaleCipherTest.kt — Unit Tests for ScytaleCipher
// ============================================================================

package com.codingadventures.scytalecipher

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

private inline fun <reified T : Throwable> captureThrown(action: () -> Unit): T {
    try {
        action()
    } catch (error: Throwable) {
        if (error is T) return error
        throw BootstrapAssertionError(
            "expected ${T::class.java.name}, got ${error.javaClass.name}",
        )
    }
    throw BootstrapAssertionError("expected ${T::class.java.name}, but nothing was thrown")
}

fun buildSuite(): Suite {
    val suite = Suite()
    registerGeneratedClassicalCipherFixtureCases(suite)

    // =========================================================================
    // 1. encrypt
    // =========================================================================

    suite.add("encryptSimple") {
        // "HELLOSPARTANS" key=4 → cols HORS|EST_|LPA_|LAN_ → "HORSEST LPA LAN "
        expect(ScytaleCipher.encrypt("HELLOSPARTANS", 4)).toBe("HORSEST LPA LAN ")
        Verdict.Pass
    }

    suite.add("encryptKey2") {
        expect(ScytaleCipher.encrypt("ABCDEF", 2)).toBe("ACEBDF")
        Verdict.Pass
    }

    suite.add("encryptKey3Even") {
        expect(ScytaleCipher.encrypt("ABCDEF", 3)).toBe("ADBECF")
        Verdict.Pass
    }

    suite.add("encryptPadsLastRow") {
        // "HELLO" key=3: [H E L][L O _] → cols HL|EO|L_ → "HLEOL "
        expect(ScytaleCipher.encrypt("HELLO", 3)).toBe("HLEOL ")
        Verdict.Pass
    }

    suite.add("encryptEmptyString") {
        expect(ScytaleCipher.encrypt("", 3)).toBe("")
        Verdict.Pass
    }

    suite.add("encryptSingleRow") {
        expect(ScytaleCipher.encrypt("ABCD", 4)).toBe("ABCD")
        Verdict.Pass
    }

    suite.add("encryptPreservesNonAlpha") {
        // "ABCCDD" key=3: [A B C][C D D] → cols AC|BD|CD → "ACBDCD"
        expect(ScytaleCipher.encrypt("ABCCDD", 3)).toBe("ACBDCD")
        Verdict.Pass
    }

    // =========================================================================
    // 2. decrypt
    // =========================================================================

    suite.add("decryptSimple") {
        expect(ScytaleCipher.decrypt("HORSEST LPA LAN ", 4)).toBe("HELLOSPARTANS")
        Verdict.Pass
    }

    suite.add("decryptKey2") {
        expect(ScytaleCipher.decrypt("ACEBDF", 2)).toBe("ABCDEF")
        Verdict.Pass
    }

    suite.add("decryptKey3") {
        expect(ScytaleCipher.decrypt("ADBECF", 3)).toBe("ABCDEF")
        Verdict.Pass
    }

    suite.add("decryptStripsPadding") {
        expect(ScytaleCipher.decrypt("HLEOL ", 3)).toBe("HELLO")
        Verdict.Pass
    }

    suite.add("decryptEmptyString") {
        expect(ScytaleCipher.decrypt("", 4)).toBe("")
        Verdict.Pass
    }

    suite.add("portableScalarRaggedAndPaddingVectorsMatch") {
        expect(ScytaleCipher.encrypt("A😀Bé", 3)).toBe("Aé😀 B ")
        expect(ScytaleCipher.decrypt("Aé😀 B ", 3)).toBe("A😀Bé")
        expect(ScytaleCipher.encrypt("Ae\u0301B", 3)).toBe("ABe \u0301 ")
        expect(ScytaleCipher.decrypt("ABe \u0301 ", 3)).toBe("Ae\u0301B")
        expect(ScytaleCipher.decrypt("ABCDEF", 4)).toBe("ACEFBD")
        expect(ScytaleCipher.decrypt("A\tB ", 2)).toBe("AB\t")
        expect(ScytaleCipher.decrypt("A\u00a0\t \n ", 3)).toBe("A\t\n\u00a0")
        Verdict.Pass
    }

    // =========================================================================
    // 3. roundtrip
    // =========================================================================

    suite.add("roundtripNoSpecialChars") {
        val texts = listOf("HELLOSPARTANS", "ABCDEFGHIJKLMNOP", "ATTACKATDAWN")
        val keys  = listOf(2, 3, 4, 5)
        for (text in texts) for (key in keys) {
            if (key <= text.length) {
                expect(ScytaleCipher.decrypt(ScytaleCipher.encrypt(text, key), key)).toBe(text)
            }
        }
        Verdict.Pass
    }

    suite.add("roundtripWithSpacesInMiddle") {
        val text = "HELLO WORLD"
        expect(ScytaleCipher.decrypt(ScytaleCipher.encrypt(text, 4), 4)).toBe(text)
        Verdict.Pass
    }

    // =========================================================================
    // 4. Input validation
    // =========================================================================

    suite.add("encryptRejectsKey1") {
        expectThrown { ScytaleCipher.encrypt("HELLO", 1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("encryptRejectsKey0") {
        expectThrown { ScytaleCipher.encrypt("HELLO", 0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("encryptRejectsNegativeKey") {
        expectThrown { ScytaleCipher.encrypt("HELLO", -1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("encryptRejectsKeyTooLarge") {
        expectThrown { ScytaleCipher.encrypt("HI", 5) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("decryptRejectsKey1") {
        expectThrown { ScytaleCipher.decrypt("KHOOR", 1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    // =========================================================================
    // 5. bruteForce
    // =========================================================================

    suite.add("bruteForceTooShortReturnsEmpty") {
        expect(ScytaleCipher.bruteForce("HI").size).toBe(0)
        expect(ScytaleCipher.bruteForce("HEL").size).toBe(0)
        Verdict.Pass
    }

    suite.add("bruteForceReturnsCorrectKeys") {
        val results = ScytaleCipher.bruteForce("ACEBDF")  // length 6 → keys 2, 3
        expect(results[0].key).toBe(2)
        expect(results[1].key).toBe(3)
        Verdict.Pass
    }

    suite.add("bruteForceContainsCorrectDecryption") {
        val ciphertext = ScytaleCipher.encrypt("HELLOSPARTANS", 4)
        val results = ScytaleCipher.bruteForce(ciphertext)
        expect(results.any { it.key == 4 && it.text == "HELLOSPARTANS" }).toBeTrue()
        Verdict.Pass
    }

    suite.add("bruteForceRejectsOversizedScalarInput") {
        val oversized = "A".repeat(ScytaleCipher.MAX_BRUTE_FORCE_TEXT_LENGTH + 1)
        val error = captureThrown<IllegalArgumentException> { ScytaleCipher.bruteForce(oversized) }
        expect(error.message).toBe("scytale-brute-force-limit")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
