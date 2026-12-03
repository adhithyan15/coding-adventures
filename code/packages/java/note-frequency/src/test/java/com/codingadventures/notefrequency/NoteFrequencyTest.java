package com.codingadventures.notefrequency;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

final class NoteFrequencyTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "noteFrequency/parseNoteExtractsFields", NoteFrequencyTest::parseNoteExtractsFields);
        addCheck(suite, "noteFrequency/lowercaseLettersAreNormalized", NoteFrequencyTest::lowercaseLettersAreNormalized);
        addCheck(suite, "noteFrequency/malformedNotesThrow", NoteFrequencyTest::malformedNotesThrow);
        addCheck(suite, "noteFrequency/unsupportedSpellingsThrow", NoteFrequencyTest::unsupportedSpellingsThrow);
        addCheck(suite, "noteFrequency/semitoneOffsetsMatchExamples", NoteFrequencyTest::semitoneOffsetsMatchExamples);
        addCheck(suite, "noteFrequency/frequenciesMatchExamples", NoteFrequencyTest::frequenciesMatchExamples);
    }

    private static void addCheck(Suite suite, String id, Runnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(
                                FailureIds.NOT_DEEP_EQUAL,
                                e.getMessage() == null ? "assertion failed" : e.getMessage());
                    }
                });
    }

    static void parseNoteExtractsFields() {
        Note note = NoteFrequency.parseNote("C#5");
        expect(note.letter()).toBe("C");
        expect(note.accidental()).toBe("#");
        expect(note.octave()).toBe(5);
    }

    static void lowercaseLettersAreNormalized() {
        expect(NoteFrequency.parseNote("g4").toString()).toBe("G4");
    }

    static void malformedNotesThrow() {
        for (String value : new String[] {"", "A", "H4", "#4", "4A", "A##4", "Bb"}) {
            expectThrown(() -> NoteFrequency.parseNote(value))
                    .toThrow(IllegalArgumentException.class);
        }
    }

    static void unsupportedSpellingsThrow() {
        expectThrown(() -> new Note("E", "#", 4)).toThrow(IllegalArgumentException.class);
    }

    static void semitoneOffsetsMatchExamples() {
        expect(NoteFrequency.parseNote("A4").semitonesFromA4()).toBe(0);
        expect(NoteFrequency.parseNote("A5").semitonesFromA4()).toBe(12);
        expect(NoteFrequency.parseNote("A3").semitonesFromA4()).toBe(-12);
        expect(NoteFrequency.parseNote("C4").semitonesFromA4()).toBe(-9);
    }

    static void frequenciesMatchExamples() {
        expect(Math.abs(NoteFrequency.parseNote("A4").frequency() - 440.0) <= 1.0e-12).toBeTrue();
        expect(Math.abs(NoteFrequency.parseNote("A5").frequency() - 880.0) <= 1.0e-12).toBeTrue();
        expect(Math.abs(NoteFrequency.parseNote("A3").frequency() - 220.0) <= 1.0e-12).toBeTrue();
        expect(Math.abs(NoteFrequency.noteToFrequency("C4") - 261.6255653005986) <= 1.0e-12)
                .toBeTrue();
        expect(
                Math.abs(
                        NoteFrequency.noteToFrequency("C#4") - NoteFrequency.noteToFrequency("Db4"))
                        <= 1.0e-12)
                .toBeTrue();
    }
}
