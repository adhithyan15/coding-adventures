using System.Text;
using CodingAdventures.NoteFrequency;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.NoteFrequency.Tests;

public static class NoteFrequencyTests
{
    public static void Register(Suite suite)
    {
        suite.Add("NoteFrequencyTests/ParseNoteExtractsFields", _ =>
        {
            var note = NoteFrequency.ParseNote("C#5");
            Expect(note.Letter).ToBe("C");
            Expect(note.Accidental).ToBe("#");
            Expect(note.Octave).ToBe(5);
            return Verdict.Pass;
        });

        suite.Add("NoteFrequencyTests/LowercaseLettersAreNormalized", _ =>
        {
            Expect(NoteFrequency.ParseNote("g4").ToString()).ToBe("G4");
            return Verdict.Pass;
        });

        suite.Add("NoteFrequencyTests/MalformedNotesThrow", _ =>
        {
            foreach (var value in new[] { "", "A", "H4", "#4", "4A", "A##4", "Bb" })
            {
                Expect(() => NoteFrequency.ParseNote(value)).ToThrow<ArgumentException>();
            }

            return Verdict.Pass;
        });

        suite.Add("NoteFrequencyTests/UnsupportedSpellingsThrow", _ =>
        {
            Expect(() => new Note("E", "#", 4)).ToThrow<ArgumentException>();
            return Verdict.Pass;
        });

        suite.Add("NoteFrequencyTests/SemitoneOffsetsMatchExamples", _ =>
        {
            Expect(NoteFrequency.ParseNote("A4").SemitonesFromA4()).ToBe(0);
            Expect(NoteFrequency.ParseNote("A5").SemitonesFromA4()).ToBe(12);
            Expect(NoteFrequency.ParseNote("A3").SemitonesFromA4()).ToBe(-12);
            Expect(NoteFrequency.ParseNote("C4").SemitonesFromA4()).ToBe(-9);
            return Verdict.Pass;
        });

        suite.Add("NoteFrequencyTests/FrequenciesMatchExamples", _ =>
        {
            Expect(NoteFrequency.ParseNote("A4").Frequency()).ToBeCloseTo(440.0, 12);
            Expect(NoteFrequency.ParseNote("A5").Frequency()).ToBeCloseTo(880.0, 12);
            Expect(NoteFrequency.ParseNote("A3").Frequency()).ToBeCloseTo(220.0, 12);
            Expect(NoteFrequency.NoteToFrequency("C4")).ToBeCloseTo(261.6255653005986, 12);
            Expect(NoteFrequency.NoteToFrequency("C#4")).ToBeCloseTo(NoteFrequency.NoteToFrequency("Db4"), 12);
            return Verdict.Pass;
        });
    }

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain checks stdout usability cleanly below.
        }

        var suite = new Suite();
        Register(suite);
        return RunMain.Run(suite, args);
    }
}
