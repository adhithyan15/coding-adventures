package com.codingadventures.notefrequency

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object NoteFrequencyTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        suite.registerTest("NoteFrequencyTest/parseNote_extracts_fields", ::parseNoteExtractsFields)
        suite.registerTest("NoteFrequencyTest/lowercase_letters_are_normalized", ::lowercaseLettersAreNormalized)
        suite.registerTest("NoteFrequencyTest/malformed_notes_throw", ::malformedNotesThrow)
        suite.registerTest("NoteFrequencyTest/unsupported_spellings_throw", ::unsupportedSpellingsThrow)
        suite.registerTest("NoteFrequencyTest/semitone_offsets_match_examples", ::semitoneOffsetsMatchExamples)
        suite.registerTest("NoteFrequencyTest/frequencies_match_examples", ::frequenciesMatchExamples)
    }

    private fun parseNoteExtractsFields() {
        val note = NoteFrequency.parseNote("C#5")
        expect(note.letter).toBe("C")
        expect(note.accidental).toBe("#")
        expect(note.octave).toBe(5)
    }

    private fun lowercaseLettersAreNormalized() {
        expect(NoteFrequency.parseNote("g4").toString()).toBe("G4")
    }

    private fun malformedNotesThrow() {
        listOf("", "A", "H4", "#4", "4A", "A##4", "Bb").forEach { value ->
            expectThrown { NoteFrequency.parseNote(value) }.toThrow<IllegalArgumentException>()
        }
    }

    private fun unsupportedSpellingsThrow() {
        expectThrown { Note("E", "#", 4) }.toThrow<IllegalArgumentException>()
    }

    private fun semitoneOffsetsMatchExamples() {
        expect(NoteFrequency.parseNote("A4").semitonesFromA4()).toBe(0)
        expect(NoteFrequency.parseNote("A5").semitonesFromA4()).toBe(12)
        expect(NoteFrequency.parseNote("A3").semitonesFromA4()).toBe(-12)
        expect(NoteFrequency.parseNote("C4").semitonesFromA4()).toBe(-9)
    }

    private fun frequenciesMatchExamples() {
        expect(NoteFrequency.parseNote("A4").frequency()).toBeCloseTo(440.0, 12)
        expect(NoteFrequency.parseNote("A5").frequency()).toBeCloseTo(880.0, 12)
        expect(NoteFrequency.parseNote("A3").frequency()).toBeCloseTo(220.0, 12)
        expect(NoteFrequency.noteToFrequency("C4")).toBeCloseTo(261.6255653005986, 12)
        expect(NoteFrequency.noteToFrequency("C#4")).toBeCloseTo(NoteFrequency.noteToFrequency("Db4"), 12)
    }
}
