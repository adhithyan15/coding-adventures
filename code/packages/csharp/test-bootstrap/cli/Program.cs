using System.Text;
using CodingAdventures.TestBootstrap.L0;
using CodingAdventures.TestBootstrap.Tfv;

namespace CodingAdventures.TestBootstrap.Cli;

/// <summary>
/// Standalone TF01 self-corpus CLI replaying all 85 cases from
/// <c>code/specs/fixtures/test-bootstrap-v1/cases.tfv</c> (TF01h section 7).
/// </summary>
public static class Program
{
    private const string CorpusRelativePath = "code/specs/fixtures/test-bootstrap-v1/cases.tfv";

    /// <summary>Entry point supporting <c>--seed &lt;u64&gt;</c> and <c>--sabotage always-pass</c>.</summary>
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

        if (!RunOptions.TryParseArgs(args, out _, out _))
        {
            return RunMain.Run(new Suite(), args);
        }

        string corpusPath;
        try
        {
            corpusPath = FindCorpusPath();
        }
        catch (Exception ex)
        {
            Console.Error.Write($"test-bootstrap: {ex.Message}\n");
            return 1;
        }

        string tfvText = File.ReadAllText(corpusPath, new UTF8Encoding(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true));
        Suite suite;
        try
        {
            suite = SelfCorpus.BuildSuite(tfvText);
        }
        catch (InvalidTfvException ex)
        {
            Console.Error.Write($"test-bootstrap: {CorpusRelativePath} failed to parse: {ex.Message}\n");
            return 1;
        }

        return RunMain.Run(suite, args);
    }

    private static string FindCorpusPath()
    {
        foreach (string start in new[] { Directory.GetCurrentDirectory(), AppContext.BaseDirectory })
        {
            DirectoryInfo? dir = new(start);
            while (dir != null)
            {
                string candidate = Path.Combine(dir.FullName, "code", "specs", "fixtures", "test-bootstrap-v1", "cases.tfv");
                if (File.Exists(candidate))
                {
                    return candidate;
                }

                dir = dir.Parent;
            }
        }

        throw new FileNotFoundException($"could not locate {CorpusRelativePath} above working directory or application base");
    }
}
