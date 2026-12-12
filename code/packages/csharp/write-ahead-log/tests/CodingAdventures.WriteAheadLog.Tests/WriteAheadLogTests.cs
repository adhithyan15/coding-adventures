using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.WriteAheadLog;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.WriteAheadLog.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="WalWriter"/> and <see cref="WalReader"/>.
/// Exercises length-prefixed record persistence, appending, truncation handling, and validation
/// without external test framework dependencies.
/// </summary>
public static class WriteAheadLogTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("write-ahead-log/version-exists", _ =>
        {
            Expect(WriteAheadLogPackage.Version).ToBe("0.1.0");
            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/append-record-writes-length-prefixed-payloads", _ =>
        {
            var path = TempPath();
            try
            {
                using (var writer = new WalWriter(path))
                {
                    writer.AppendRecord([1, 2, 3]);
                    writer.AppendRecord([4, 5]);
                }

                Expect(File.ReadAllBytes(path)).ToEqual(new byte[] { 3, 0, 0, 0, 1, 2, 3, 2, 0, 0, 0, 4, 5 });
            }
            finally
            {
                DeleteIfExists(path);
            }

            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/reader-returns-records-in-order-then-null", _ =>
        {
            var path = TempPath();
            try
            {
                using (var writer = new WalWriter(path))
                {
                    writer.AppendRecord([10, 20]);
                    writer.AppendRecord([30]);
                }

                using var reader = new WalReader(path);

                Expect(reader.ReadNext()).ToEqual(new byte[] { 10, 20 });
                Expect(reader.ReadNext()).ToEqual(new byte[] { 30 });
                Expect(reader.ReadNext()).ToBeNull();
            }
            finally
            {
                DeleteIfExists(path);
            }

            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/empty-records-round-trip", _ =>
        {
            var path = TempPath();
            try
            {
                using (var writer = new WalWriter(path))
                {
                    writer.AppendRecord([]);
                }

                using var reader = new WalReader(path);

                var record = reader.ReadNext();
                Expect(record).ToNotBeNull();
                Expect(record!).ToHaveLength(0);
                Expect(reader.ReadNext()).ToBeNull();
            }
            finally
            {
                DeleteIfExists(path);
            }

            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/writer-appends-to-existing-log", _ =>
        {
            var path = TempPath();
            try
            {
                using (var writer = new WalWriter(path))
                {
                    writer.AppendRecord([1]);
                }

                using (var writer = new WalWriter(path))
                {
                    writer.AppendRecord([2, 3]);
                }

                using var reader = new WalReader(path);

                Expect(reader.ReadNext()).ToEqual(new byte[] { 1 });
                Expect(reader.ReadNext()).ToEqual(new byte[] { 2, 3 });
                Expect(reader.ReadNext()).ToBeNull();
            }
            finally
            {
                DeleteIfExists(path);
            }

            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/partial-length-prefix-is-eof", _ =>
        {
            var path = TempPath();
            try
            {
                File.WriteAllBytes(path, [2, 0]);

                using var reader = new WalReader(path);

                Expect(reader.ReadNext()).ToBeNull();
            }
            finally
            {
                DeleteIfExists(path);
            }

            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/truncated-payload-throws", _ =>
        {
            var path = TempPath();
            try
            {
                File.WriteAllBytes(path, [4, 0, 0, 0, 1, 2]);

                using var reader = new WalReader(path);

                Expect(() => reader.ReadNext()).ToThrow<EndOfStreamException>();
            }
            finally
            {
                DeleteIfExists(path);
            }

            return Verdict.Pass;
        });

        suite.Add("write-ahead-log/invalid-arguments-are-rejected", _ =>
        {
            Expect(() => new WalWriter("")).ToThrow<ArgumentException>();
            Expect(() => new WalReader("")).ToThrow<ArgumentException>();
            Expect(() => new WalReader(Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString("N"))))
                .ToThrow<FileNotFoundException>();
            return Verdict.Pass;
        });

        return suite;
    }

    private static string TempPath()
    {
        return Path.Combine(Path.GetTempPath(), $"{Guid.NewGuid():N}.wal");
    }

    private static void DeleteIfExists(string path)
    {
        if (File.Exists(path))
        {
            File.Delete(path);
        }
    }
}
