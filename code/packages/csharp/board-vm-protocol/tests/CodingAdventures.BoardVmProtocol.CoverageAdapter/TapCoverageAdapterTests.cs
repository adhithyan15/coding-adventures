using System.Text;
using System.Text.RegularExpressions;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;

namespace CodingAdventures.BoardVmProtocol.Tests;

public sealed class TapCoverageAdapterTests
{
    private static readonly string[] ExpectedTapNames =
    [
        "cobs-terminal-full-block-boundaries",
        "bvm09-live-corpus",
        "frame-slices-version-flags-and-crc-order",
        "injected-failure-witness",
        "public-values-defensively-own-arrays",
        "typed-null-and-invalid-range-refusals",
        "crc-and-uleb-bounded-oracles",
        "header-count-does-not-consume-body",
        "strict-unicode-and-payload-bounds"
    ];

    [Fact]
    public async Task RetainsTheProductionModuleLoadedByTheCoverageRunWhenRequested()
    {
        var custodyRoot = Environment.GetEnvironmentVariable("BVM13_COVERAGE_CUSTODY_DIR");
        if (string.IsNullOrEmpty(custodyRoot)) return;
        Assert.True(Path.IsPathFullyQualified(custodyRoot), "coverage custody directory is an explicit absolute path");

        // This method runs inside VSTest after Coverlet's MSBuild target has
        // instrumented the production module. Copy the image from the assembly
        // actually loaded by this test process while that image is still live.
        _ = BoardVmCodec.Crc16(new byte[] { 1 });
        var assembly = typeof(BoardVmCodec).Assembly;
        var assemblyPath = assembly.Location;
        var pdbPath = Path.ChangeExtension(assemblyPath, ".pdb");
        Assert.True(File.Exists(assemblyPath), "loaded production assembly path exists");
        Assert.True(File.Exists(pdbPath), "loaded production PDB path exists");

        Directory.CreateDirectory(custodyRoot);
        var assemblyBytes = await File.ReadAllBytesAsync(assemblyPath);
        var pdbBytes = await File.ReadAllBytesAsync(pdbPath);
        var retainedAssembly = Path.Combine(custodyRoot, "CodingAdventures.BoardVmProtocol.loaded.dll");
        var retainedPdb = Path.Combine(custodyRoot, "CodingAdventures.BoardVmProtocol.loaded.pdb");
        var retainedMetadata = Path.Combine(custodyRoot, "loaded-module.json");
        Assert.False(File.Exists(retainedAssembly) || File.Exists(retainedPdb) || File.Exists(retainedMetadata),
            "loaded coverage artifacts are never overwritten");
        await File.WriteAllBytesAsync(retainedAssembly, assemblyBytes);
        await File.WriteAllBytesAsync(retainedPdb, pdbBytes);
        var metadata = new
        {
            loaded_assembly = assemblyPath,
            loaded_assembly_name = assembly.GetName().Name,
            loaded_module_version_id = assembly.ManifestModule.ModuleVersionId,
            loaded_assembly_sha256 = Convert.ToHexString(SHA256.HashData(assemblyBytes)).ToLowerInvariant(),
            loaded_pdb = pdbPath,
            loaded_pdb_sha256 = Convert.ToHexString(SHA256.HashData(pdbBytes)).ToLowerInvariant(),
            retained_assembly = retainedAssembly,
            retained_pdb = retainedPdb
        };
        await File.WriteAllTextAsync(retainedMetadata,
            JsonSerializer.Serialize(metadata, new JsonSerializerOptions { WriteIndented = true }) + "\n");
    }

    [Fact]
    public void InvokesTheActualL0SuiteAndChecksItsNamedTapResults()
    {
        var result = Program.RunSuite(Program.BuildSuite());
        Assert.Equal(0, result.ExitCode);
        Assert.Contains("TAP version 14\n", result.Stdout);
        var plan = Regex.Match(result.Stdout, "(?m)^1\\.\\.(\\d+)$");
        Assert.True(plan.Success, "TAP plan line is present");
        var expectedCount = int.Parse(plan.Groups[1].Value, System.Globalization.CultureInfo.InvariantCulture);
        var results = Regex.Matches(result.Stdout, "(?m)^(ok|not ok) ([1-9]) - ([a-z0-9-]+)$");
        Assert.Equal(expectedCount, results.Count);
        Assert.Equal(9, expectedCount);
        Assert.Equal(Enumerable.Range(1, ExpectedTapNames.Length).Select(value => value.ToString(System.Globalization.CultureInfo.InvariantCulture)),
            results.Select(row => row.Groups[2].Value));
        Assert.Equal(ExpectedTapNames, results.Select(row => row.Groups[3].Value));
        Assert.All(results, row => Assert.Equal("ok", row.Groups[1].Value));
        Assert.Equal(string.Empty, result.Stderr);
        Assert.Equal(
            "TAP version 14\n# tf-lane: csharp\n# tf-seed: 0\n1..9\n" +
            "ok 1 - cobs-terminal-full-block-boundaries\n" +
            "ok 2 - bvm09-live-corpus\n" +
            "ok 3 - frame-slices-version-flags-and-crc-order\n" +
            "ok 4 - injected-failure-witness\n" +
            "ok 5 - public-values-defensively-own-arrays\n" +
            "ok 6 - typed-null-and-invalid-range-refusals\n" +
            "ok 7 - crc-and-uleb-bounded-oracles\n" +
            "ok 8 - header-count-does-not-consume-body\n" +
            "ok 9 - strict-unicode-and-payload-bounds\n",
            result.Stdout);
        Assert.DoesNotContain("not ok ", result.Stdout);
    }

    [Fact]
    public void ActualL0RunnerReturnsFailureForInjectedNamedTestFailure()
    {
        var result = Program.RunSuite(Program.BuildSuite(injectFailure: true));
        Assert.Equal(1, result.ExitCode);
        AssertInjectedTapDisposition(result.Stdout);
    }

    [Fact]
    public void CleanupCannotClaimReapWithoutObservedChildExitAndSettledReaders()
    {
        Assert.Throws<InvalidOperationException>(() => RequireCleanupConfirmed(false, true, true));
        Assert.Throws<InvalidOperationException>(() => RequireCleanupConfirmed(true, false, true));
        Assert.Throws<InvalidOperationException>(() => RequireCleanupConfirmed(true, true, false));
        RequireCleanupConfirmed(true, true, true);
    }

    [Fact]
    public async Task InjectedFailureExitsThroughTheActualDotnetConsoleProcess()
    {
        var dotnetRoot = Environment.GetEnvironmentVariable("DOTNET_ROOT");
        Assert.False(string.IsNullOrWhiteSpace(dotnetRoot), "DOTNET_ROOT identifies the selected runtime host");
        var host = Path.Combine(dotnetRoot!, OperatingSystem.IsWindows() ? "dotnet.exe" : "dotnet");
        Assert.True(File.Exists(host), "selected dotnet host exists");
        var testAssembly = typeof(Program).Assembly.Location;
        Assert.True(File.Exists(testAssembly), "the exact TAP runner DLL loaded by this adapter exists");
        var runnerAssembly = typeof(Program).Assembly.Location;
        var runnerPdb = Path.ChangeExtension(runnerAssembly, ".pdb");
        Assert.True(File.Exists(runnerPdb), "the actual TAP runner PDB exists");
        var hostHashBefore = await HashFileAsync(host);
        var runnerHashBefore = await HashFileAsync(runnerAssembly);
        var runnerPdbHashBefore = await HashFileAsync(runnerPdb);

        using var process = new Process
        {
            StartInfo = new ProcessStartInfo(host)
            {
                WorkingDirectory = Path.GetDirectoryName(testAssembly)!,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                UseShellExecute = false
            }
        };
        process.StartInfo.ArgumentList.Add("exec");
        process.StartInfo.ArgumentList.Add(testAssembly);
        process.StartInfo.ArgumentList.Add("--inject-failure");
        Assert.True(process.Start(), "dotnet host started");

        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var stdoutTask = ReadBoundedAsync(process.StandardOutput.BaseStream, 32 * 1024, timeout.Token, () => KillChild(process));
        var stderrTask = ReadBoundedAsync(process.StandardError.BaseStream, 32 * 1024, timeout.Token, () => KillChild(process));
        try
        {
            await Task.WhenAll(process.WaitForExitAsync(timeout.Token), stdoutTask, stderrTask);
        }
        catch (OperationCanceledException)
        {
            KillChild(process);
            using var cleanup = new CancellationTokenSource(TimeSpan.FromSeconds(2));
            var childExitConfirmed = false;
            try
            {
                await process.WaitForExitAsync(cleanup.Token);
                childExitConfirmed = process.HasExited;
            }
            catch (OperationCanceledException)
            {
                // An expired cleanup deadline is not evidence that the child
                // exited. The explicit check below turns that into a failed
                // witness instead of claiming a reap.
            }

            if (!stdoutTask.IsCompleted || !stderrTask.IsCompleted)
            {
                try { await Task.WhenAll(stdoutTask, stderrTask).WaitAsync(cleanup.Token); }
                catch (OperationCanceledException)
                {
                    // Reader cancellation is recorded separately from child
                    // exit confirmation and remains a bounded cleanup result.
                }
            }
            RequireCleanupConfirmed(childExitConfirmed, stdoutTask.IsCompleted, stderrTask.IsCompleted);
            throw new TimeoutException($"injected TAP process exceeded 15 seconds; child exit confirmed, stdout reader canceled={stdoutTask.IsCanceled}, stderr reader canceled={stderrTask.IsCanceled}");
        }

        var stdout = await stdoutTask;
        var stderr = await stderrTask;
        Assert.False(stdout.Truncated, "injected TAP stdout stayed within its bound");
        Assert.False(stderr.Truncated, "injected TAP stderr stayed within its bound");
        Assert.Equal(1, process.ExitCode);
        var stdoutText = Encoding.UTF8.GetString(stdout.Bytes);
        var stderrText = Encoding.UTF8.GetString(stderr.Bytes);
        AssertInjectedTapDisposition(stdoutText);
        Assert.Equal(string.Empty, stderrText);

        var hostHashAfter = await HashFileAsync(host);
        var runnerHashAfter = await HashFileAsync(runnerAssembly);
        var runnerPdbHashAfter = await HashFileAsync(runnerPdb);
        Assert.Equal(hostHashBefore, hostHashAfter);
        Assert.Equal(runnerHashBefore, runnerHashAfter);
        Assert.Equal(runnerPdbHashBefore, runnerPdbHashAfter);
        var receipt = new
        {
            dotnet_host = host,
            dotnet_sha256_before = hostHashBefore,
            dotnet_sha256_after = hostHashAfter,
            argv = new[] { host, "exec", testAssembly, "--inject-failure" },
            cwd = Path.GetDirectoryName(testAssembly),
            returncode = process.ExitCode,
            runner_assembly = runnerAssembly,
            runner_assembly_sha256_before = runnerHashBefore,
            runner_assembly_sha256_after = runnerHashAfter,
            runner_pdb = runnerPdb,
            runner_pdb_sha256_before = runnerPdbHashBefore,
            runner_pdb_sha256_after = runnerPdbHashAfter,
            stdout_base64 = Convert.ToBase64String(stdout.Bytes),
            stderr_base64 = Convert.ToBase64String(stderr.Bytes)
        };
        var receiptPath = Path.Combine(AppContext.BaseDirectory, "bvm13-injected-tap-process.json");
        await File.WriteAllTextAsync(receiptPath, JsonSerializer.Serialize(receipt, new JsonSerializerOptions { WriteIndented = true }) + "\n");
    }

    private static async Task<string> HashFileAsync(string path) =>
        Convert.ToHexString(SHA256.HashData(await File.ReadAllBytesAsync(path))).ToLowerInvariant();

    private static void AssertInjectedTapDisposition(string stdout)
    {
        Assert.StartsWith("TAP version 14\n", stdout, StringComparison.Ordinal);
        Assert.Matches("(?m)^1\\.\\.9$", stdout);
        var rows = Regex.Matches(stdout, "(?m)^(ok|not ok) ([1-9]) - ([a-z0-9-]+)$");
        Assert.Equal(9, rows.Count);
        Assert.Equal(Enumerable.Range(1, 9).Select(value => value.ToString(System.Globalization.CultureInfo.InvariantCulture)),
            rows.Select(row => row.Groups[2].Value));
        var expectedRows = ExpectedTapNames.ToHashSet(StringComparer.Ordinal);
        Assert.Equal(ExpectedTapNames, rows.Select(row => row.Groups[3].Value));
        Assert.Equal(expectedRows, rows.Select(row => row.Groups[3].Value).ToHashSet(StringComparer.Ordinal));
        Assert.Equal(
            "TAP version 14\n# tf-lane: csharp\n# tf-seed: 0\n1..9\n" +
            "ok 1 - cobs-terminal-full-block-boundaries\n" +
            "not ok 2 - bvm09-live-corpus\n" +
            "  ---\n  failure_id: \"panic\"\n  message: \"injected-failure-witness\"\n  ...\n" +
            "ok 3 - frame-slices-version-flags-and-crc-order\n" +
            "not ok 4 - injected-failure-witness\n" +
            "  ---\n  failure_id: \"panic\"\n  message: \"injected-failure-witness\"\n  ...\n" +
            "ok 5 - public-values-defensively-own-arrays\n" +
            "ok 6 - typed-null-and-invalid-range-refusals\n" +
            "ok 7 - crc-and-uleb-bounded-oracles\n" +
            "ok 8 - header-count-does-not-consume-body\n" +
            "ok 9 - strict-unicode-and-payload-bounds\n",
            stdout);

        var expectedFailures = new HashSet<string>(StringComparer.Ordinal)
        {
            "bvm09-live-corpus",
            "injected-failure-witness"
        };
        var failures = rows.Where(row => row.Groups[1].Value == "not ok").ToArray();
        Assert.Equal(expectedFailures, failures.Select(row => row.Groups[3].Value).ToHashSet(StringComparer.Ordinal));
        Assert.Equal(7, rows.Count - failures.Length);

        var diagnostics = Regex.Matches(stdout,
            """(?ms)^not ok \d+ - (?<name>[a-z0-9-]+)\r?\n  ---\r?\n  failure_id: "panic"\r?\n  message: "injected-failure-witness"\r?\n  \.\.\.""");
        Assert.Equal(2, diagnostics.Count);
        Assert.Equal(expectedFailures, diagnostics.Select(match => match.Groups["name"].Value).ToHashSet(StringComparer.Ordinal));
    }

    private static void RequireCleanupConfirmed(bool childExitConfirmed, bool stdoutSettled, bool stderrSettled)
    {
        if (!childExitConfirmed)
            throw new InvalidOperationException("injected TAP cleanup incomplete: child exit was not confirmed");
        if (!stdoutSettled || !stderrSettled)
            throw new InvalidOperationException("injected TAP cleanup incomplete: pipe readers were not settled");
    }

    private static void KillChild(Process process)
    {
        try
        {
            if (!process.HasExited) process.Kill(entireProcessTree: true);
        }
        catch (InvalidOperationException)
        {
            // The child may exit between HasExited and Kill; WaitForExit below
            // remains the bounded reap boundary.
        }
    }

    private static async Task<(byte[] Bytes, bool Truncated)> ReadBoundedAsync(
        Stream stream,
        int maximumBytes,
        CancellationToken cancellationToken,
        Action onLimit)
    {
        var buffer = new byte[1024];
        using var output = new MemoryStream();
        while (true)
        {
            var read = await stream.ReadAsync(buffer.AsMemory(), cancellationToken);
            if (read == 0) return (output.ToArray(), false);
            var remaining = maximumBytes - checked((int)output.Length);
            if (read > remaining)
            {
                if (remaining > 0) output.Write(buffer, 0, remaining);
                onLimit();
                return (output.ToArray(), true);
            }
            output.Write(buffer, 0, read);
        }
    }
}
