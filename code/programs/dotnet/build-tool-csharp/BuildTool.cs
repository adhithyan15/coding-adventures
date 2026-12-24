namespace CodingAdventures.BuildTool.CSharp;

using System.Collections.Concurrent;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

// build-tool -- Incremental monorepo builder in C#
// =================================================
//
// This file keeps the entire C# port in one place so the educational story is
// easy to follow. The structure mirrors the other build-tool implementations in
// the repo:
//
//   discovery  -> walk BUILD files and infer package metadata
//   resolver   -> parse language manifests and build the dependency graph
//   git diff   -> determine what changed relative to origin/main
//   hasher     -> fall back to content hashing when git diff is unavailable
//   executor   -> run BUILD commands in topological batches
//   reporter   -> print a compact build summary
//   planner    -> emit JSON plans for CI and debugging

public sealed record PackageSpec(
    string Name,
    string Path,
    IReadOnlyList<string> BuildCommands,
    string Language,
    IReadOnlyList<string> ExtraToolchains,
    bool IsStarlark = false,
    IReadOnlyList<string>? DeclaredSources = null,
    string? BuildFileName = null,
    string? BuildFileSha256 = null);

public sealed record ToolchainPackageSnapshot(
    string Name,
    string Language,
    IReadOnlyDictionary<string, string> BuildFiles);

public sealed record ToolchainDiagnostic(
    string Code,
    string Severity,
    string? Package);

public sealed record ToolchainDetectionResult(
    string Outcome,
    IReadOnlyDictionary<string, bool> Toolchains,
    IReadOnlyList<ToolchainDiagnostic> Diagnostics);

public sealed record BuildResult(
    string PackageName,
    string Status,
    double Duration,
    string Stdout,
    string Stderr,
    int ReturnCode);

public sealed record CacheEntry(
    string PackageHash,
    string DepsHash,
    string LastBuilt,
    string Status);

public sealed class BuildPlanPackageEntry
{
    [JsonPropertyName("name")]
    public string Name { get; init; } = string.Empty;

    [JsonPropertyName("rel_path")]
    public string RelativePath { get; init; } = string.Empty;

    [JsonPropertyName("language")]
    public string Language { get; init; } = string.Empty;

    [JsonPropertyName("build_commands")]
    public List<string> BuildCommands { get; init; } = [];
}

public sealed class BuildPlan
{
    [JsonPropertyName("schema_version")]
    public int SchemaVersion { get; init; }

    [JsonPropertyName("diff_base")]
    public string DiffBase { get; init; } = "origin/main";

    [JsonPropertyName("force")]
    public bool Force { get; init; }

    [JsonPropertyName("affected_packages")]
    public List<string>? AffectedPackages { get; init; }

    [JsonPropertyName("packages")]
    public List<BuildPlanPackageEntry> Packages { get; init; } = [];

    [JsonPropertyName("dependency_edges")]
    public List<List<string>> DependencyEdges { get; init; } = [];

    [JsonPropertyName("languages_needed")]
    public Dictionary<string, bool> LanguagesNeeded { get; init; } = [];
}

public sealed class CliOptions
{
    public string? Root { get; init; }
    public bool Force { get; init; }
    public bool DryRun { get; init; }
    public int? Jobs { get; init; }
    public string Language { get; init; } = "all";
    public string DiffBase { get; init; } = "origin/main";
    public string CacheFile { get; init; } = ".build-cache.json";
    public bool EmitPlan { get; init; }
    public string PlanFile { get; init; } = "build-plan.json";
    public bool DetectLanguages { get; init; }
    public bool ValidateBuildFiles { get; init; }
    public bool Help { get; init; }
}

public static class Cli
{
    public static CliOptions Parse(string[] args)
    {
        var values = new Dictionary<string, string?>(StringComparer.Ordinal)
        {
            ["language"] = "all",
            ["diff-base"] = "origin/main",
            ["cache-file"] = ".build-cache.json",
            ["plan-file"] = "build-plan.json",
        };
        var flags = new HashSet<string>(StringComparer.Ordinal);

        for (var i = 0; i < args.Length; i++)
        {
            var arg = args[i];
            if (!arg.StartsWith("--", StringComparison.Ordinal))
            {
                throw new ArgumentException($"Unexpected positional argument: {arg}");
            }

            var key = arg[2..];
            switch (key)
            {
                case "force":
                case "dry-run":
                case "emit-plan":
                case "detect-languages":
                case "validate-build-files":
                case "help":
                    flags.Add(key);
                    break;
                case "root":
                case "jobs":
                case "language":
                case "diff-base":
                case "cache-file":
                case "plan-file":
                    if (i + 1 >= args.Length)
                    {
                        throw new ArgumentException($"Missing value for --{key}");
                    }

                    values[key] = args[++i];
                    break;
                default:
                    throw new ArgumentException($"Unknown option: {arg}");
            }
        }

        int? jobs = null;
        if (values.TryGetValue("jobs", out var jobsText) && !string.IsNullOrWhiteSpace(jobsText))
        {
            if (!int.TryParse(jobsText, out var parsedJobs) || parsedJobs <= 0)
            {
                throw new ArgumentException("--jobs must be a positive integer");
            }

            jobs = parsedJobs;
        }

        return new CliOptions
        {
            Root = values.GetValueOrDefault("root"),
            Force = flags.Contains("force"),
            DryRun = flags.Contains("dry-run"),
            Jobs = jobs,
            Language = values["language"] ?? "all",
            DiffBase = values["diff-base"] ?? "origin/main",
            CacheFile = values["cache-file"] ?? ".build-cache.json",
            EmitPlan = flags.Contains("emit-plan"),
            PlanFile = values["plan-file"] ?? "build-plan.json",
            DetectLanguages = flags.Contains("detect-languages"),
            ValidateBuildFiles = flags.Contains("validate-build-files"),
            Help = flags.Contains("help"),
        };
    }

    public static string HelpText() =>
        """
        Usage: build-tool [options]

        Options:
          --root <dir>               Repo root directory (auto-detect from .git if not given)
          --force                    Rebuild everything regardless of cache
          --dry-run                  Show what would build without executing builds
          --jobs <n>                 Maximum number of parallel build jobs
          --language <lang>          Only build packages of this language
          --diff-base <ref>          Git ref to diff against (default: origin/main)
          --cache-file <file>        Path to the build cache file (default: .build-cache.json)
          --emit-plan                Write a build plan JSON file and exit
          --plan-file <file>         Path to write the build plan (default: build-plan.json)
          --detect-languages         Emit CI toolchain flags and exit
          --validate-build-files     Validate CI/build contracts before continuing
          --help                     Show this help message
        """;
}

public sealed class DirectedGraph
{
    private readonly Dictionary<string, HashSet<string>> _forward = new(StringComparer.Ordinal);
    private readonly Dictionary<string, HashSet<string>> _reverse = new(StringComparer.Ordinal);

    public void AddNode(string name)
    {
        if (!_forward.ContainsKey(name))
        {
            _forward[name] = new HashSet<string>(StringComparer.Ordinal);
        }

        if (!_reverse.ContainsKey(name))
        {
            _reverse[name] = new HashSet<string>(StringComparer.Ordinal);
        }
    }

    public void AddEdge(string from, string to)
    {
        AddNode(from);
        AddNode(to);
        _forward[from].Add(to);
        _reverse[to].Add(from);
    }

    public bool HasNode(string name) => _forward.ContainsKey(name);

    public IReadOnlyCollection<string> Successors(string name) =>
        _forward.TryGetValue(name, out var successors)
            ? successors.OrderBy(value => value, StringComparer.Ordinal).ToArray()
            : [];

    public IReadOnlyCollection<string> Predecessors(string name) =>
        _reverse.TryGetValue(name, out var predecessors)
            ? predecessors.OrderBy(value => value, StringComparer.Ordinal).ToArray()
            : [];

    public IReadOnlyList<IReadOnlyList<string>> IndependentGroups()
    {
        var inDegree = _reverse.ToDictionary(
            entry => entry.Key,
            entry => entry.Value.Count,
            StringComparer.Ordinal);

        var currentLevel = inDegree
            .Where(entry => entry.Value == 0)
            .Select(entry => entry.Key)
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToList();

        var groups = new List<IReadOnlyList<string>>();
        var processed = 0;

        while (currentLevel.Count > 0)
        {
            groups.Add(currentLevel.ToArray());
            processed += currentLevel.Count;

            var nextLevel = new SortedSet<string>(StringComparer.Ordinal);
            foreach (var node in currentLevel)
            {
                foreach (var successor in _forward[node])
                {
                    inDegree[successor] -= 1;
                    if (inDegree[successor] == 0)
                    {
                        nextLevel.Add(successor);
                    }
                }
            }

            currentLevel = nextLevel.ToList();
        }

        if (processed != _forward.Count)
        {
            throw new InvalidOperationException("Dependency graph contains a cycle");
        }

        return groups;
    }

    public HashSet<string> AffectedNodes(IEnumerable<string> changed)
    {
        var affected = new HashSet<string>(StringComparer.Ordinal);
        foreach (var node in changed)
        {
            if (!HasNode(node))
            {
                continue;
            }

            affected.Add(node);
            foreach (var dependent in TransitiveDependents(node))
            {
                affected.Add(dependent);
            }
        }

        return affected;
    }

    public HashSet<string> TransitiveDependents(string node)
    {
        var visited = new HashSet<string>(StringComparer.Ordinal);
        var stack = new Stack<string>();

        if (_forward.TryGetValue(node, out var directDependents))
        {
            foreach (var dependent in directDependents)
            {
                stack.Push(dependent);
            }
        }

        while (stack.Count > 0)
        {
            var current = stack.Pop();
            if (!visited.Add(current))
            {
                continue;
            }

            foreach (var next in _forward[current])
            {
                stack.Push(next);
            }
        }

        return visited;
    }

    public HashSet<string> TransitiveDependencies(string node)
    {
        var visited = new HashSet<string>(StringComparer.Ordinal);
        var stack = new Stack<string>();

        if (_reverse.TryGetValue(node, out var directDependencies))
        {
            foreach (var dependency in directDependencies)
            {
                stack.Push(dependency);
            }
        }

        while (stack.Count > 0)
        {
            var current = stack.Pop();
            if (!visited.Add(current))
            {
                continue;
            }

            foreach (var dependency in _reverse[current])
            {
                stack.Push(dependency);
            }
        }

        return visited;
    }

    public IReadOnlyList<(string From, string To)> Edges() =>
        _forward
            .OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .SelectMany(entry => entry.Value.OrderBy(value => value, StringComparer.Ordinal)
                .Select(value => (entry.Key, value)))
            .ToArray();
}

public static class ToolchainDetection
{
    public const int MaxBuildBytes = 65_536;
    public const int MaxBuildLines = 4_096;
    public const int MaxAggregateBuildBytes = 1_048_576;

    private const string DeclarationPrefix = "# needs-toolchain:";

    private static readonly string[] CanonicalToolchainNames =
    [
        "cpp", "dart", "dotnet", "elixir", "go", "haskell", "java", "kotlin",
        "lua", "ocaml", "perl", "python", "ruby", "rust", "swift", "typescript",
    ];

    private static readonly HashSet<string> CanonicalToolchainSet =
        new(CanonicalToolchainNames, StringComparer.Ordinal);

    public static IReadOnlyList<string> CanonicalToolchains { get; } =
        Array.AsReadOnly(CanonicalToolchainNames);

    public static string ToolchainForLanguage(string language) =>
        language switch
        {
            "wasm" or "adj" => "rust",
            "c" or "cpp" => "cpp",
            "csharp" or "fsharp" or "dotnet" => "dotnet",
            _ when CanonicalToolchainSet.Contains(language) => language,
            _ => throw new ArgumentException($"Unsupported implementation language: {language}.", nameof(language)),
        };

    public static IReadOnlyList<string> ParseExtraToolchains(string rawContent)
    {
        if (Encoding.UTF8.GetByteCount(rawContent) > MaxBuildBytes || LogicalLineCount(rawContent) > MaxBuildLines)
        {
            return [];
        }

        var declarations = new List<string>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        var lines = rawContent.Split('\n');
        for (var index = 0; index < lines.Length; index++)
        {
            var line = lines[index].TrimStart(' ', '\t');
            if (index < lines.Length - 1 && line.EndsWith('\r'))
            {
                line = line[..^1];
            }

            line = line.TrimEnd(' ', '\t');

            if (!line.StartsWith(DeclarationPrefix, StringComparison.Ordinal))
            {
                continue;
            }

            var suffix = line[DeclarationPrefix.Length..];
            if (suffix.Length == 0 || (suffix[0] != ' ' && suffix[0] != '\t'))
            {
                continue;
            }

            var name = suffix.Trim(' ', '\t');
            if (CanonicalToolchainSet.Contains(name) && seen.Add(name))
            {
                declarations.Add(name);
            }
        }

        return declarations;
    }

    public static IReadOnlyList<string> ExtraToolchainsForSnapshot(
        IReadOnlyDictionary<string, string> buildFiles,
        string platform)
    {
        foreach (var filename in BuildFileCandidates(platform))
        {
            if (buildFiles.TryGetValue(filename, out var content))
            {
                return ParseExtraToolchains(content);
            }
        }

        return [];
    }

    public static ToolchainDetectionResult EvaluateSnapshot(
        string platform,
        bool forceFull,
        IReadOnlyList<ToolchainPackageSnapshot> packages,
        IReadOnlyList<string>? scheduledPackages,
        IReadOnlyList<string> forcedToolchains)
    {
        ValidateSnapshotLimits(packages);
        var packageSpecs = packages
            .Select(package => new PackageSpec(
                package.Name,
                string.Empty,
                [],
                package.Language,
                ExtraToolchainsForSnapshot(package.BuildFiles, platform)))
            .ToArray();
        return EvaluatePackages(packageSpecs, scheduledPackages, forceFull, forcedToolchains);
    }

    public static ToolchainDetectionResult EvaluatePackages(
        IReadOnlyList<PackageSpec> packages,
        IReadOnlyCollection<string>? scheduledPackages,
        bool forceFull,
        IReadOnlyCollection<string> forcedToolchains) =>
        EvaluatePackagesCore(packages, scheduledPackages, forceFull, forcedToolchains, true);

    public static ToolchainDetectionResult EvaluateProductionPackages(
        IReadOnlyList<PackageSpec> packages,
        IReadOnlyCollection<string>? scheduledPackages,
        bool forceFull,
        IReadOnlyCollection<string> forcedToolchains) =>
        EvaluatePackagesCore(packages, scheduledPackages, forceFull, forcedToolchains, false);

    private static ToolchainDetectionResult EvaluatePackagesCore(
        IReadOnlyList<PackageSpec> packages,
        IReadOnlyCollection<string>? scheduledPackages,
        bool forceFull,
        IReadOnlyCollection<string> forcedToolchains,
        bool validateForceFullLanguages)
    {
        var toolchains = CanonicalToolchains.ToDictionary(
            toolchain => toolchain,
            _ => forceFull,
            StringComparer.Ordinal);
        var selected = scheduledPackages is null
            ? packages
            : packages.Where(package => scheduledPackages.Contains(package.Name, StringComparer.Ordinal)).ToArray();

        if (!forceFull || validateForceFullLanguages)
        {
            foreach (var package in selected)
            {
                string toolchain;
                try
                {
                    toolchain = ToolchainForLanguage(package.Language);
                }
                catch (ArgumentException)
                {
                    return Unsupported(package.Name);
                }

                if (!forceFull)
                {
                    toolchains[toolchain] = true;
                    foreach (var extraToolchain in package.ExtraToolchains)
                    {
                        toolchains[extraToolchain] = true;
                    }
                }
            }
        }

        foreach (var forcedToolchain in forcedToolchains)
        {
            if (!CanonicalToolchainSet.Contains(forcedToolchain))
            {
                return Unsupported(null);
            }

            toolchains[forcedToolchain] = true;
        }

        return new ToolchainDetectionResult("ok", toolchains, []);
    }

    private static ToolchainDetectionResult Unsupported(string? package) =>
        new(
            "error",
            new Dictionary<string, bool>(StringComparer.Ordinal),
            [new ToolchainDiagnostic("TOOLCHAIN_UNSUPPORTED", "error", package)]);

    private static IReadOnlyList<string> BuildFileCandidates(string platform) =>
        platform switch
        {
            "darwin" => ["BUILD_mac", "BUILD_mac_and_linux", "BUILD"],
            "linux" => ["BUILD_linux", "BUILD_mac_and_linux", "BUILD"],
            "windows" or "win32" => ["BUILD_windows", "BUILD"],
            _ => throw new ArgumentException($"Unsupported target platform: {platform}.", nameof(platform)),
        };

    private static void ValidateSnapshotLimits(IReadOnlyList<ToolchainPackageSnapshot> packages)
    {
        long aggregateBytes = 0;
        foreach (var package in packages)
        {
            foreach (var content in package.BuildFiles.Values)
            {
                var byteCount = Encoding.UTF8.GetByteCount(content);
                aggregateBytes += byteCount;
                if (byteCount > MaxBuildBytes || LogicalLineCount(content) > MaxBuildLines)
                {
                    throw new ArgumentException("Toolchain BUILD snapshot exceeds its per-file resource ceiling.", nameof(packages));
                }
            }
        }

        if (aggregateBytes > MaxAggregateBuildBytes)
        {
            throw new ArgumentException("Toolchain BUILD snapshot exceeds its aggregate resource ceiling.", nameof(packages));
        }
    }

    private static int LogicalLineCount(string content) => content.Count(character => character == '\n') + 1;
}

public static class Discovery
{
    private const int MaximumBuildFileBytes = 1024 * 1024;
    private const int MaximumDiscoveryEntries = 1_000_000;
    private static readonly Regex StarlarkMarker = new(
        @"(?m)^\s*(?:load\s*\(|_targets\s*=)",
        RegexOptions.CultureInvariant | RegexOptions.NonBacktracking);
    private static readonly Regex StarlarkLoad = new(
        @"(?m)^\s*load\s*\(",
        RegexOptions.CultureInvariant | RegexOptions.NonBacktracking);
    private static readonly Regex CanonicalRuleLoad = new(
        @"(?m)^\s*load\(""code/packages/starlark/library-rules/(?<file>[a-z_]+_library)\.star"",\s*""(?<symbol>[a-z_]+_library)""\)\s*$",
        RegexOptions.CultureInvariant | RegexOptions.NonBacktracking);
    private static readonly IReadOnlyDictionary<string, string> CanonicalRuleSymbols =
        new Dictionary<string, string>(StringComparer.Ordinal)
        {
            ["elixir_library"] = "elixir_library",
            ["go_library"] = "go_library",
            ["java_library"] = "java_library",
            ["kotlin_library"] = "kotlin_library",
            ["python_library"] = "python_library",
            ["ruby_library"] = "ruby_library",
            ["rust_library"] = "rust_library",
            ["typescript_library"] = "ts_library",
        };
    private static readonly UTF8Encoding StrictUtf8 = new(
        encoderShouldEmitUTF8Identifier: false,
        throwOnInvalidBytes: true);

    public static readonly HashSet<string> SkipDirs = new(StringComparer.Ordinal)
    {
        ".git",
        ".hg",
        ".svn",
        ".venv",
        ".tox",
        ".mypy_cache",
        ".pytest_cache",
        ".ruff_cache",
        "__pycache__",
        "node_modules",
        "vendor",
        "dist",
        "build",
        "target",
        ".claude",
        "Pods",
        ".dart_tool",
        ".build",
        "_build",
        "dist-newstyle",
        ".gradle",
        "gradle-build",
        "bin",
        "obj",
    };

    private static readonly HashSet<string> KnownLanguages = new(StringComparer.Ordinal)
    {
        "python", "ruby", "go", "typescript", "rust", "elixir", "lua", "perl",
        "swift", "dart", "haskell", "wasm", "java", "kotlin", "c", "cpp",
        "csharp", "fsharp", "dotnet", "ocaml", "starlark", "mosaic", "twig", "adj",
    };

    private static IReadOnlyList<string> ReadLinesFromContent(string content) =>
        content
            .Replace("\r\n", "\n", StringComparison.Ordinal)
            .Replace('\r', '\n')
            .Split('\n')
            .Select(line => line.Trim())
            .Where(line => line.Length > 0 && !line.StartsWith('#'))
            .ToArray();

    public static string InferLanguage(string directoryPath)
    {
        return TryGetDiscoveryBucket(directoryPath, out var bucket, out _)
            ? KnownLanguages.Contains(bucket) ? bucket : "unknown"
            : "unknown";
    }

    private static bool TryGetDiscoveryBucket(
        string directoryPath,
        out string bucket,
        out bool isProgram)
    {
        var parts = directoryPath
            .Replace('\\', '/')
            .Split('/', StringSplitOptions.RemoveEmptyEntries);
        for (var index = parts.Length - 2; index >= 0; index--)
        {
            if (parts[index] is not ("packages" or "programs"))
            {
                continue;
            }

            bucket = parts[index + 1];
            isProgram = parts[index] == "programs";
            return true;
        }

        bucket = string.Empty;
        isProgram = false;
        return false;
    }

    public static string InferPackageName(string directoryPath, string language)
    {
        var baseName = Path.GetFileName(directoryPath.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar));
        var found = TryGetDiscoveryBucket(directoryPath, out _, out var isProgram);
        // ADJ rulebook packages (specs/ADJ-PACKAGES.md) are named by their whole path
        // below packages/adj, so facts/physics and formulas/physics stay distinct.
        if (language == "adj" && found && !isProgram)
        {
            var parts = directoryPath
                .Replace('\\', '/')
                .Split('/', StringSplitOptions.RemoveEmptyEntries);
            var boundary = Array.FindLastIndex(
                parts,
                parts.Length - 2,
                part => part is "packages" or "programs");
            if (parts.Length > boundary + 2)
            {
                return $"{language}/{string.Join('/', parts[(boundary + 2)..])}";
            }
        }

        return found && isProgram
            ? $"{language}/programs/{baseName}"
            : $"{language}/{baseName}";
    }

    public static IReadOnlyList<PackageSpec> DiscoverPackages(string codeRoot, string? platformOverride = null)
    {
        var packages = new List<PackageSpec>();
        var fullCodeRoot = Path.GetFullPath(codeRoot);
        var repositoryRoot = Path.GetDirectoryName(fullCodeRoot)
            ?? throw new InvalidDataException("code root has no repository parent");
        using var secureScope = SecureSourceFileReader.RetainRepositoryRoot(repositoryRoot);
        var discoveryEntries = 0;
        Walk(
            fullCodeRoot,
            repositoryRoot,
            packages,
            platformOverride,
            secureScope,
            ref discoveryEntries);
        secureScope.Validate();
        packages.Sort((left, right) => StringComparer.Ordinal.Compare(left.Name, right.Name));
        return packages;
    }

    private static void Walk(
        string directory,
        string repositoryRoot,
        List<PackageSpec> packages,
        string? platformOverride,
        SecureSourceFileReader.Scope secureScope,
        ref int discoveryEntries)
    {
        var directoryName = Path.GetFileName(directory);
        if (SkipDirs.Contains(directoryName))
        {
            return;
        }

        var remainingEntries = MaximumDiscoveryEntries - discoveryEntries;
        var entries = secureScope.EnumerateDirectory(directory, remainingEntries);
        discoveryEntries = checked(discoveryEntries + entries.Count);
        var buildFileName = GetBuildFileName(entries, platformOverride);
        var packageRoot = Path.GetRelativePath(repositoryRoot, directory).Replace('\\', '/');
        var conventionalRoot = TryGetDiscoveryBucket(directory, out _, out _);
        var registeredSiteRoot = Hasher.IsRegisteredLegacySiteRoot(packageRoot);
        if (buildFileName is not null && (conventionalRoot || registeredSiteRoot))
        {
            var language = registeredSiteRoot ? "unknown" : InferLanguage(directory);
            var buildFile = Path.Combine(directory, buildFileName);
            var rawBytes = secureScope.ReadFile(
                buildFile,
                MaximumBuildFileBytes,
                MaximumBuildFileBytes).Content;
            var rawContent = StrictUtf8.GetString(rawBytes);
            var sourceDeclaration = ReadSourceDeclaration(rawContent);
            packages.Add(new PackageSpec(
                InferPackageName(directory, language),
                Path.GetFullPath(directory),
                ReadLinesFromContent(rawContent),
                language,
                ToolchainDetection.ParseExtraToolchains(rawContent),
                sourceDeclaration.IsStarlark,
                sourceDeclaration.DeclaredSources,
                buildFileName,
                Convert.ToHexString(SHA256.HashData(rawBytes)).ToLowerInvariant()));
            return;
        }

        foreach (var child in entries
                     .Where(entry => entry.Kind == SecureDirectoryEntryKind.Directory)
                     .OrderBy(entry => entry.Name, StringComparer.Ordinal))
        {
            Walk(
                Path.Combine(directory, child.Name),
                repositoryRoot,
                packages,
                platformOverride,
                secureScope,
                ref discoveryEntries);
        }
    }

    private static string? GetBuildFileName(
        IReadOnlyList<SecureDirectoryEntry> entries,
        string? platformOverride)
    {
        var platform = platformOverride ?? PlatformName();
        var regularNames = entries
            .Where(entry => entry.Kind == SecureDirectoryEntryKind.Regular)
            .Select(entry => entry.Name)
            .ToHashSet(StringComparer.Ordinal);
        if (platform == "darwin" && regularNames.Contains("BUILD_mac"))
        {
            return "BUILD_mac";
        }
        if (platform == "linux" && regularNames.Contains("BUILD_linux"))
        {
            return "BUILD_linux";
        }
        if (platform is "win32" or "windows" && regularNames.Contains("BUILD_windows"))
        {
            return "BUILD_windows";
        }
        if (platform is "darwin" or "linux" && regularNames.Contains("BUILD_mac_and_linux"))
        {
            return "BUILD_mac_and_linux";
        }
        return regularNames.Contains("BUILD") ? "BUILD" : null;
    }

    internal static (bool IsStarlark, IReadOnlyList<string> DeclaredSources) ReadSourceDeclaration(
        string source)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (Encoding.UTF8.GetByteCount(source) > MaximumBuildFileBytes)
        {
            throw new InvalidDataException("BUILD source exceeds the bounded discovery limit");
        }
        var isStarlark = StarlarkMarker.IsMatch(source);
        if (!isStarlark)
        {
            return (false, []);
        }

        var parsed = ParseDeclaredSources(source);
        ValidateCanonicalStarlarkSource(source, parsed.AssignmentPositions);
        return (true, parsed.Sources.OrderBy(value => value, StringComparer.Ordinal).ToArray());
    }

    private static (HashSet<string> Sources, List<int> AssignmentPositions) ParseDeclaredSources(string source)
    {
        var sources = new HashSet<string>(StringComparer.Ordinal);
        var assignmentPositions = new List<int>();
        var index = 0;
        while (index < source.Length)
        {
            if (source[index] == '#')
            {
                SkipComment(source, ref index);
                continue;
            }
            if (source[index] is '\'' or '"')
            {
                SkipStringLiteral(source, ref index);
                continue;
            }
            if (!IsIdentifierStart(source[index]))
            {
                index++;
                continue;
            }

            var start = index++;
            while (index < source.Length && IsIdentifierPart(source[index]))
            {
                index++;
            }
            if (!source.AsSpan(start, index - start).SequenceEqual("srcs"))
            {
                continue;
            }

            var expressionIndex = index;
            SkipTrivia(source, ref expressionIndex);
            if (expressionIndex >= source.Length || source[expressionIndex] != '=')
            {
                continue;
            }
            expressionIndex++;
            assignmentPositions.Add(start);
            ParseSourceListExpression(source, ref expressionIndex, sources);
            index = expressionIndex;
        }
        return (sources, assignmentPositions);
    }

    private static void ValidateCanonicalStarlarkSource(
        string source,
        IReadOnlyList<int> sourceAssignmentPositions)
    {
        var loadCalls = FindTopLevelCalls(source, "load");
        if (loadCalls.Count != 1)
        {
            throw new InvalidDataException("BUILD must load exactly one canonical library rule");
        }
        var loadSource = source[loadCalls[0].Start..(loadCalls[0].Close + 1)];
        var load = CanonicalRuleLoad.Match(loadSource);
        if (!load.Success || load.Index != 0 || load.Length != loadSource.Length)
        {
            throw new InvalidDataException("BUILD must load exactly one canonical library rule");
        }
        var file = load.Groups["file"].Value;
        var symbol = load.Groups["symbol"].Value;
        if (!CanonicalRuleSymbols.TryGetValue(file, out var expectedSymbol) || symbol != expectedSymbol)
        {
            throw new InvalidDataException("BUILD loads an unsupported Starlark rule");
        }

        var targets = FindTargetsList(source);
        var calls = FindDirectTargetCalls(source, targets, symbol);
        if (calls.Count == 0 || sourceAssignmentPositions.Count != calls.Count)
        {
            throw new InvalidDataException("every Starlark target must declare srcs directly");
        }
        foreach (var call in calls)
        {
            var directAssignments = FindDirectArgumentAssignments(source, call, "srcs");
            if (directAssignments.Count != 1 ||
                !sourceAssignmentPositions.Contains(directAssignments[0]) ||
                ContainsDoubleStar(source, call.Open + 1, call.Close))
            {
                throw new InvalidDataException("Starlark target source declarations must use the direct strict form");
            }
        }
    }

    private static List<(int Start, int Open, int Close)> FindTopLevelCalls(
        string source,
        string identifier)
    {
        var calls = new List<(int Start, int Open, int Close)>();
        var delimiterDepth = 0;
        var index = 0;
        while (index < source.Length)
        {
            if (source[index] == '#')
            {
                SkipComment(source, ref index);
                continue;
            }
            if (source[index] is '\'' or '"')
            {
                SkipStringLiteral(source, ref index);
                continue;
            }
            if (source[index] is '(' or '[' or '{')
            {
                delimiterDepth++;
                index++;
                continue;
            }
            if (source[index] is ')' or ']' or '}')
            {
                if (delimiterDepth == 0)
                {
                    throw new InvalidDataException("BUILD delimiters are malformed");
                }
                delimiterDepth--;
                index++;
                continue;
            }
            if (!IsIdentifierStart(source[index]))
            {
                index++;
                continue;
            }

            var start = index++;
            while (index < source.Length && IsIdentifierPart(source[index]))
            {
                index++;
            }
            if (delimiterDepth != 0 ||
                !IsModuleStatementStart(source, start) ||
                !source.AsSpan(start, index - start).SequenceEqual(identifier))
            {
                continue;
            }
            var open = index;
            SkipTrivia(source, ref open);
            if (open >= source.Length || source[open] != '(')
            {
                continue;
            }
            var close = FindMatchingDelimiter(source, open, '(', ')');
            calls.Add((start, open, close));
            index = close + 1;
        }
        if (delimiterDepth != 0)
        {
            throw new InvalidDataException("BUILD delimiters are malformed");
        }
        return calls;
    }

    private static List<int> FindDirectArgumentAssignments(
        string source,
        (int Open, int Close) call,
        string identifier)
    {
        var assignments = new List<int>();
        var nestedDepth = 0;
        var index = call.Open + 1;
        while (index < call.Close)
        {
            if (source[index] == '#')
            {
                SkipComment(source, ref index);
                continue;
            }
            if (source[index] is '\'' or '"')
            {
                SkipStringLiteral(source, ref index);
                continue;
            }
            if (source[index] is '(' or '[' or '{')
            {
                nestedDepth++;
                index++;
                continue;
            }
            if (source[index] is ')' or ']' or '}')
            {
                if (nestedDepth == 0)
                {
                    throw new InvalidDataException("Starlark target arguments are malformed");
                }
                nestedDepth--;
                index++;
                continue;
            }
            if (!IsIdentifierStart(source[index]))
            {
                index++;
                continue;
            }

            var start = index++;
            while (index < call.Close && IsIdentifierPart(source[index]))
            {
                index++;
            }
            if (nestedDepth != 0 ||
                !source.AsSpan(start, index - start).SequenceEqual(identifier))
            {
                continue;
            }
            var equals = index;
            SkipTrivia(source, ref equals);
            if (equals < call.Close && source[equals] == '=')
            {
                assignments.Add(start);
            }
        }
        if (nestedDepth != 0)
        {
            throw new InvalidDataException("Starlark target arguments are malformed");
        }
        return assignments;
    }

    private static (int Open, int Close) FindTargetsList(string source)
    {
        (int Open, int Close)? result = null;
        var index = 0;
        while (index < source.Length)
        {
            if (source[index] == '#')
            {
                SkipComment(source, ref index);
                continue;
            }
            if (source[index] is '\'' or '"')
            {
                SkipStringLiteral(source, ref index);
                continue;
            }
            if (!IsIdentifierStart(source[index]))
            {
                index++;
                continue;
            }
            var start = index++;
            while (index < source.Length && IsIdentifierPart(source[index]))
            {
                index++;
            }
            if (!source.AsSpan(start, index - start).SequenceEqual("_targets"))
            {
                continue;
            }
            if (!IsModuleStatementStart(source, start))
            {
                continue;
            }
            var cursor = index;
            SkipTrivia(source, ref cursor);
            if (cursor >= source.Length || source[cursor++] != '=')
            {
                continue;
            }
            SkipTrivia(source, ref cursor);
            if (cursor >= source.Length || source[cursor] != '[' || result is not null)
            {
                throw new InvalidDataException("BUILD must contain one literal _targets list");
            }
            result = (cursor, FindMatchingDelimiter(source, cursor, '[', ']'));
            index = result.Value.Close + 1;
        }
        return result ?? throw new InvalidDataException("BUILD does not declare _targets");
    }

    private static List<(int Open, int Close)> FindDirectTargetCalls(
        string source,
        (int Open, int Close) targets,
        string symbol)
    {
        var calls = new List<(int Open, int Close)>();
        var index = targets.Open + 1;
        while (index < targets.Close)
        {
            SkipTrivia(source, ref index);
            if (index >= targets.Close)
            {
                break;
            }
            if (!IsIdentifierStart(source[index]))
            {
                throw new InvalidDataException("_targets entries must be direct canonical rule calls");
            }
            var start = index++;
            while (index < targets.Close && IsIdentifierPart(source[index]))
            {
                index++;
            }
            if (!source.AsSpan(start, index - start).SequenceEqual(symbol))
            {
                throw new InvalidDataException("_targets contains a noncanonical target call");
            }
            SkipTrivia(source, ref index);
            if (index >= targets.Close || source[index] != '(')
            {
                throw new InvalidDataException("_targets entry is not a direct call");
            }
            var close = FindMatchingDelimiter(source, index, '(', ')');
            calls.Add((index, close));
            index = close + 1;
            SkipTrivia(source, ref index);
            if (index < targets.Close)
            {
                if (source[index] != ',')
                {
                    throw new InvalidDataException("_targets entries must be comma-separated");
                }
                index++;
            }
        }
        return calls;
    }

    private static int FindMatchingDelimiter(
        string source,
        int openingIndex,
        char opening,
        char closing)
    {
        var depth = 0;
        var index = openingIndex;
        while (index < source.Length)
        {
            if (source[index] == '#')
            {
                SkipComment(source, ref index);
                continue;
            }
            if (source[index] is '\'' or '"')
            {
                SkipStringLiteral(source, ref index);
                continue;
            }
            if (source[index] == opening)
            {
                depth++;
            }
            else if (source[index] == closing && --depth == 0)
            {
                return index;
            }
            index++;
        }
        throw new InvalidDataException("BUILD delimiter is unterminated");
    }

    private static bool ContainsDoubleStar(string source, int start, int end)
    {
        var index = start;
        while (index < end)
        {
            if (source[index] == '#')
            {
                SkipComment(source, ref index);
                continue;
            }
            if (source[index] is '\'' or '"')
            {
                SkipStringLiteral(source, ref index);
                continue;
            }
            if (source[index] == '*' && index + 1 < end && source[index + 1] == '*')
            {
                return true;
            }
            index++;
        }
        return false;
    }

    private static void ParseSourceListExpression(
        string source,
        ref int index,
        HashSet<string> sources)
    {
        while (true)
        {
            SkipTrivia(source, ref index);
            if (index >= source.Length || source[index] != '[')
            {
                throw new InvalidDataException("BUILD srcs must be a literal string list");
            }
            index++;
            ParseSourceList(source, ref index, sources);
            SkipTrivia(source, ref index);
            if (index >= source.Length || source[index] != '+')
            {
                if (index < source.Length && source[index] is not (',' or ')' or ']'))
                {
                    throw new InvalidDataException("BUILD srcs expression is unsupported");
                }
                return;
            }
            index++;
        }
    }

    private static void ParseSourceList(
        string source,
        ref int index,
        HashSet<string> sources)
    {
        var expectValue = true;
        while (true)
        {
            SkipTrivia(source, ref index);
            if (index >= source.Length)
            {
                throw new InvalidDataException("BUILD srcs list is unterminated");
            }
            if (source[index] == ']')
            {
                index++;
                return;
            }
            if (!expectValue || source[index] is not ('\'' or '"'))
            {
                throw new InvalidDataException("BUILD srcs must contain only string literals");
            }
            sources.Add(ReadStringLiteral(source, ref index));
            SkipTrivia(source, ref index);
            if (index >= source.Length)
            {
                throw new InvalidDataException("BUILD srcs list is unterminated");
            }
            if (source[index] == ']')
            {
                index++;
                return;
            }
            if (source[index] != ',')
            {
                throw new InvalidDataException("BUILD srcs list is malformed");
            }
            index++;
            expectValue = true;
        }
    }

    private static string ReadStringLiteral(string source, ref int index)
    {
        var quote = source[index++];
        if (index + 1 < source.Length && source[index] == quote && source[index + 1] == quote)
        {
            throw new InvalidDataException("triple-quoted BUILD srcs strings are unsupported");
        }
        var value = new StringBuilder();
        while (index < source.Length)
        {
            var character = source[index++];
            if (character == quote)
            {
                return value.ToString();
            }
            if (character is '\r' or '\n')
            {
                throw new InvalidDataException("BUILD string literal is unterminated");
            }
            if (character != '\\')
            {
                value.Append(character);
                continue;
            }
            if (index >= source.Length)
            {
                throw new InvalidDataException("BUILD string escape is unterminated");
            }
            var escaped = source[index++];
            value.Append(escaped switch
            {
                '\\' => '\\',
                '\'' => '\'',
                '"' => '"',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\b',
                'f' => '\f',
                _ => throw new InvalidDataException("BUILD string escape is unsupported"),
            });
        }
        throw new InvalidDataException("BUILD string literal is unterminated");
    }

    private static void SkipStringLiteral(string source, ref int index)
    {
        var quote = source[index++];
        var triple = index + 1 < source.Length && source[index] == quote && source[index + 1] == quote;
        if (triple)
        {
            index += 2;
        }
        while (index < source.Length)
        {
            if (source[index] == '\\')
            {
                index += Math.Min(2, source.Length - index);
                continue;
            }
            if (!triple && source[index] == quote)
            {
                index++;
                return;
            }
            if (triple && index + 2 < source.Length &&
                source[index] == quote && source[index + 1] == quote && source[index + 2] == quote)
            {
                index += 3;
                return;
            }
            index++;
        }
        throw new InvalidDataException("BUILD string literal is unterminated");
    }

    private static void SkipTrivia(string source, ref int index)
    {
        while (index < source.Length)
        {
            if (char.IsWhiteSpace(source[index]))
            {
                index++;
                continue;
            }
            if (source[index] != '#')
            {
                return;
            }
            SkipComment(source, ref index);
        }
    }

    private static void SkipComment(string source, ref int index)
    {
        while (index < source.Length && source[index] != '\n')
        {
            index++;
        }
    }

    private static bool IsIdentifierStart(char character) =>
        character == '_' || char.IsLetter(character);

    private static bool IsIdentifierPart(char character) =>
        character == '_' || char.IsLetterOrDigit(character);

    private static bool IsModuleStatementStart(string source, int index) =>
        index == 0 || source[index - 1] is '\n' or '\r';

    private static string PlatformName()
    {
        if (OperatingSystem.IsMacOS())
        {
            return "darwin";
        }

        if (OperatingSystem.IsWindows())
        {
            return "win32";
        }

        return "linux";
    }
}

/// <summary>
/// A package whose own manifest resolves the package itself as a dependency.
/// The conformance contract rejects this as <c>DEPENDENCY_SELF_EDGE</c>: a
/// self-edge is neither dropped nor drawn (a drawn self-loop would surface
/// later as a cycle, far from its cause). A Cargo manifest can do it with
/// nothing more than a path entry named after its own directory or its
/// <c>[package]</c> name. <see cref="Manifest"/> is repository-relative, so
/// the message never discloses the checkout root; the CLI reports it with
/// exit status 2.
/// </summary>
public sealed class DependencySelfEdgeException : Exception
{
    public DependencySelfEdgeException(string package, string manifest, string dependency)
        : base($"DEPENDENCY_SELF_EDGE: package={package} manifest={manifest} dependency={dependency}")
    {
        Package = package;
        Manifest = manifest;
        Dependency = dependency;
    }

    public string Code => "DEPENDENCY_SELF_EDGE";

    public string Package { get; }

    public string Manifest { get; }

    public string Dependency { get; }
}

public static class Resolver
{
    public static DirectedGraph ResolveDependencies(IReadOnlyList<PackageSpec> packages)
    {
        var graph = new DirectedGraph();
        foreach (var package in packages)
        {
            graph.AddNode(package.Name);
        }

        var knownNamesByLanguage = packages
            .Select(package => package.Language)
            .Distinct(StringComparer.Ordinal)
            .ToDictionary(
                language => language,
                language => BuildKnownNamesForLanguage(packages, language),
                StringComparer.Ordinal);

        foreach (var package in packages)
        {
            var knownNames = knownNamesByLanguage[package.Language];
            IReadOnlyList<string> dependencies = package.Language switch
            {
                "python" => ParsePythonDeps(package, knownNames),
                "ruby" => ParseRubyDeps(package, knownNames),
                "go" => ParseGoDeps(package, knownNames),
                "typescript" => ParseTypeScriptDeps(package, knownNames),
                "rust" => ParseRustDeps(package, knownNames),
                "wasm" => ParseRustDeps(package, knownNames),
                "elixir" => ParseElixirDeps(package, knownNames),
                "lua" => ParseLuaDeps(package, knownNames),
                "perl" => ParsePerlDeps(package, knownNames),
                "swift" => ParseSwiftDeps(package, knownNames),
                "dart" => ParseDartDeps(package, knownNames),
                "haskell" => ParseHaskellDeps(package, knownNames),
                "java" or "kotlin" => ParseGradleDeps(package, knownNames),
                "dotnet" or "csharp" or "fsharp" => ParseDotnetDeps(package, knownNames),
                _ => [],
            };

            // Step 5 of the Rust contract: a Cargo candidate resolving to the
            // crate itself (by directory alias or [package] name) is
            // rejected, neither dropped nor drawn.
            if (package.Language is "rust" or "wasm" && dependencies.Contains(package.Name, StringComparer.Ordinal))
            {
                throw new DependencySelfEdgeException(
                    package.Name,
                    RepositoryManifestPath(Path.Combine(package.Path, "Cargo.toml")),
                    package.Name);
            }

            foreach (var dependency in dependencies.Distinct(StringComparer.Ordinal))
            {
                graph.AddEdge(dependency, package.Name);
            }
        }

        return graph;
    }

    // Everything from the last `code/packages` or `code/programs` pair of
    // components on, or just the file name when there is none — the Go
    // reference's rule, so a diagnostic never discloses the checkout root.
    private static string RepositoryManifestPath(string path)
    {
        var parts = path.Replace('\\', '/').Split('/');
        for (var index = parts.Length - 2; index >= 0; index--)
        {
            if (parts[index] == "code" && parts[index + 1] is "packages" or "programs")
            {
                return string.Join('/', parts[index..]);
            }
        }

        return Path.GetFileName(path);
    }

    public static Dictionary<string, string> BuildKnownNames(IReadOnlyList<PackageSpec> packages) =>
        BuildKnownNamesForLanguage(packages, string.Empty);

    private static Dictionary<string, string> BuildKnownNamesForLanguage(
        IReadOnlyList<PackageSpec> packages,
        string language)
    {
        var known = new Dictionary<string, string>(StringComparer.Ordinal);
        var knownLanguage = new Dictionary<string, string>(StringComparer.Ordinal);
        var scope = DependencyScope(language);

        void SetKnown(string key, string value, string packagePath, string packageLanguage)
        {
            if (!known.TryGetValue(key, out var existing))
            {
                known[key] = value;
                knownLanguage[key] = packageLanguage;
                return;
            }

            var existingLanguage = knownLanguage[key];
            var existingIsProgram = existing.Contains("/programs/", StringComparison.Ordinal);
            var currentIsProgram = packagePath.Replace('\\', '/').Contains("/programs/", StringComparison.Ordinal);

            if (existingIsProgram && !currentIsProgram)
            {
                known[key] = value;
                knownLanguage[key] = packageLanguage;
                return;
            }

            if (!existingIsProgram && currentIsProgram)
            {
                return;
            }

            switch (scope)
            {
                case "wasm":
                    if (existingLanguage == "rust")
                    {
                        return;
                    }

                    if (packageLanguage == "rust")
                    {
                        known[key] = value;
                        knownLanguage[key] = packageLanguage;
                        return;
                    }

                    break;
                case "dotnet":
                    if (existingLanguage == language)
                    {
                        return;
                    }

                    if (packageLanguage == language)
                    {
                        known[key] = value;
                        knownLanguage[key] = packageLanguage;
                        return;
                    }

                    break;
            }

            if (!currentIsProgram)
            {
                known[key] = value;
                knownLanguage[key] = packageLanguage;
            }
        }

        foreach (var package in packages)
        {
            if (language.Length > 0 && !InDependencyScope(package.Language, scope))
            {
                continue;
            }

            var dirName = Path.GetFileName(package.Path).ToLowerInvariant();
            switch (package.Language)
            {
                case "python":
                    SetKnown($"coding-adventures-{dirName}", package.Name, package.Path, package.Language);
                    break;
                case "ruby":
                    SetKnown($"coding_adventures_{dirName}", package.Name, package.Path, package.Language);
                    break;
                case "go":
                    foreach (var line in File.ReadLines(Path.Combine(package.Path, "go.mod")))
                    {
                        if (line.StartsWith("module ", StringComparison.Ordinal))
                        {
                            var modulePath = line["module ".Length..].Trim().ToLowerInvariant();
                            known[modulePath] = package.Name;
                            knownLanguage[modulePath] = package.Language;
                            break;
                        }
                    }

                    break;
                case "typescript":
                    SetKnown($"@coding-adventures/{dirName}", package.Name, package.Path, package.Language);
                    SetKnown(dirName, package.Name, package.Path, package.Language);
                    TrySetPackageJsonName(package, SetKnown);
                    break;
                case "rust":
                    SetKnown(dirName, package.Name, package.Path, package.Language);
                    if (ReadCargoPackageName(package.Path) is { Length: > 0 } cargoName)
                    {
                        SetKnown(cargoName, package.Name, package.Path, package.Language);
                    }

                    break;
                case "wasm":
                    if (ReadCargoPackageName(package.Path) is { Length: > 0 } wasmCargoName)
                    {
                        SetKnown(wasmCargoName, package.Name, package.Path, package.Language);
                    }

                    break;
                case "elixir":
                    {
                        var baseName = dirName.Replace("-", "_", StringComparison.Ordinal);
                        SetKnown($"coding_adventures_{baseName}", package.Name, package.Path, package.Language);
                        SetKnown(baseName, package.Name, package.Path, package.Language);
                        TrySetRegexName(Path.Combine(package.Path, "mix.exs"), @"app:\s*:([a-z0-9_]+)", package, SetKnown);
                        break;
                    }
                case "dart":
                    {
                        var baseName = dirName.Replace("-", "_", StringComparison.Ordinal);
                        SetKnown($"coding_adventures_{baseName}", package.Name, package.Path, package.Language);
                        SetKnown(baseName, package.Name, package.Path, package.Language);
                        TrySetRegexName(Path.Combine(package.Path, "pubspec.yaml"), @"(?m)^name\s*:\s*([a-z0-9_]+)\s*$", package, SetKnown);
                        break;
                    }
                case "lua":
                    SetKnown($"coding-adventures-{dirName.Replace("_", "-", StringComparison.Ordinal)}", package.Name, package.Path, package.Language);
                    break;
                case "perl":
                    SetKnown($"coding-adventures-{dirName}", package.Name, package.Path, package.Language);
                    break;
                case "swift":
                case "java":
                case "kotlin":
                case "dotnet":
                case "csharp":
                case "fsharp":
                    SetKnown(dirName, package.Name, package.Path, package.Language);
                    break;
                case "haskell":
                    SetKnown($"coding-adventures-{dirName}", package.Name, package.Path, package.Language);
                    break;
            }
        }

        return known;
    }

    private static void TrySetPackageJsonName(
        PackageSpec package,
        Action<string, string, string, string> setKnown)
    {
        var filePath = Path.Combine(package.Path, "package.json");
        if (!File.Exists(filePath))
        {
            return;
        }

        try
        {
            using var document = JsonDocument.Parse(File.ReadAllText(filePath));
            if (document.RootElement.TryGetProperty("name", out var nameElement) &&
                nameElement.ValueKind == JsonValueKind.String &&
                nameElement.GetString() is { Length: > 0 } name)
            {
                setKnown(name.Trim().ToLowerInvariant(), package.Name, package.Path, package.Language);
            }
        }
        catch
        {
            // Ignore malformed package.json files during discovery.
        }
    }

    private static void TrySetRegexName(
        string filePath,
        string pattern,
        PackageSpec package,
        Action<string, string, string, string> setKnown)
    {
        if (!File.Exists(filePath))
        {
            return;
        }

        var match = Regex.Match(File.ReadAllText(filePath), pattern, RegexOptions.IgnoreCase);
        if (match.Success)
        {
            setKnown(match.Groups[1].Value.Trim().ToLowerInvariant(), package.Name, package.Path, package.Language);
        }
    }

    private static string DependencyScope(string language) =>
        language switch
        {
            "csharp" or "fsharp" or "dotnet" => "dotnet",
            "wasm" => "wasm",
            _ => language,
        };

    private static bool InDependencyScope(string packageLanguage, string scope) =>
        scope switch
        {
            "dotnet" => packageLanguage is "csharp" or "fsharp" or "dotnet",
            "wasm" => packageLanguage is "wasm" or "rust",
            _ => packageLanguage == scope,
        };

    private static string? ReadCargoPackageName(string packagePath)
    {
        var cargoToml = Path.Combine(packagePath, "Cargo.toml");
        if (!File.Exists(cargoToml))
        {
            return null;
        }

        // `[ \t]*`, not `\s*`: with (?m) a `\s*` after `^` runs across every
        // following blank line from each line start and backtracks when the
        // match then fails, which is quadratic in a run of blank lines. Names
        // never span lines either.
        var match = Regex.Match(File.ReadAllText(cargoToml), @"(?m)^[ \t]*name[ \t]*=[ \t]*""([^""\n]+)""");
        return match.Success ? match.Groups[1].Value.Trim().ToLowerInvariant() : null;
    }

    private static IReadOnlyList<string> ParsePythonDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var pyproject = Path.Combine(package.Path, "pyproject.toml");
        if (!File.Exists(pyproject))
        {
            return [];
        }

        var dependencies = new List<string>();
        var inDeps = false;
        foreach (var line in File.ReadLines(pyproject))
        {
            var trimmed = line.Trim();
            if (!inDeps)
            {
                if (trimmed.StartsWith("dependencies", StringComparison.Ordinal) && trimmed.Contains('=', StringComparison.Ordinal))
                {
                    var afterEquals = trimmed[(trimmed.IndexOf('=') + 1)..].Trim();
                    if (afterEquals.StartsWith("[", StringComparison.Ordinal))
                    {
                        if (afterEquals.Contains(']', StringComparison.Ordinal))
                        {
                            ExtractQuotedDeps(afterEquals, knownNames, dependencies);
                            break;
                        }

                        inDeps = true;
                        ExtractQuotedDeps(afterEquals, knownNames, dependencies);
                    }
                }

                continue;
            }

            if (trimmed.Contains(']', StringComparison.Ordinal))
            {
                ExtractQuotedDeps(trimmed, knownNames, dependencies);
                break;
            }

            ExtractQuotedDeps(trimmed, knownNames, dependencies);
        }

        return dependencies;
    }

    private static void ExtractQuotedDeps(string line, Dictionary<string, string> knownNames, List<string> dependencies)
    {
        foreach (Match match in Regex.Matches(line, @"[""']([^""']+)[""']"))
        {
            var depName = Regex.Split(match.Groups[1].Value, @"[>=<!~\s;]")[0].Trim().ToLowerInvariant();
            if (knownNames.TryGetValue(depName, out var packageName))
            {
                dependencies.Add(packageName);
            }
        }
    }

    private static IReadOnlyList<string> ParseRubyDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var gemspec = Directory
            .EnumerateFiles(package.Path, "*.gemspec", SearchOption.TopDirectoryOnly)
            .FirstOrDefault();
        if (gemspec is null)
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (Match match in Regex.Matches(File.ReadAllText(gemspec), @"spec\.add_dependency\s+[""']([^""']+)[""']"))
        {
            var gemName = match.Groups[1].Value.Trim().ToLowerInvariant();
            if (knownNames.TryGetValue(gemName, out var packageName))
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseGoDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var goMod = Path.Combine(package.Path, "go.mod");
        if (!File.Exists(goMod))
        {
            return [];
        }

        var dependencies = new List<string>();
        var inRequireBlock = false;
        foreach (var line in File.ReadLines(goMod))
        {
            var trimmed = line.Trim();
            if (trimmed == "require (")
            {
                inRequireBlock = true;
                continue;
            }

            if (trimmed == ")")
            {
                inRequireBlock = false;
                continue;
            }

            if (!inRequireBlock && !trimmed.StartsWith("require ", StringComparison.Ordinal))
            {
                continue;
            }

            var cleaned = trimmed.StartsWith("require ", StringComparison.Ordinal)
                ? trimmed["require ".Length..].Trim()
                : trimmed;
            var parts = cleaned.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length > 0 && knownNames.TryGetValue(parts[0].ToLowerInvariant(), out var packageName))
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseTypeScriptDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var packageJson = Path.Combine(package.Path, "package.json");
        if (!File.Exists(packageJson))
        {
            return [];
        }

        try
        {
            using var document = JsonDocument.Parse(File.ReadAllText(packageJson));
            var dependencies = new List<string>();
            foreach (var propertyName in new[] { "dependencies", "devDependencies" })
            {
                if (!document.RootElement.TryGetProperty(propertyName, out var block) ||
                    block.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                foreach (var property in block.EnumerateObject())
                {
                    var key = property.Name.Trim().ToLowerInvariant();
                    if (knownNames.TryGetValue(key, out var packageName))
                    {
                        dependencies.Add(packageName);
                    }
                }
            }

            return dependencies;
        }
        catch
        {
            return [];
        }
    }

    private static IReadOnlyList<string> ParseDartDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var pubspec = Path.Combine(package.Path, "pubspec.yaml");
        if (!File.Exists(pubspec))
        {
            return [];
        }

        var dependencies = new List<string>();
        var currentBlock = string.Empty;
        foreach (var line in File.ReadLines(pubspec))
        {
            var trimmed = line.Trim();
            if (trimmed.Length == 0 || trimmed.StartsWith('#'))
            {
                continue;
            }

            if (!char.IsWhiteSpace(line[0]) && trimmed.EndsWith(':'))
            {
                currentBlock = trimmed.TrimEnd(':') switch
                {
                    "dependencies" or "dev_dependencies" => trimmed.TrimEnd(':'),
                    _ => string.Empty,
                };
                continue;
            }

            if (currentBlock.Length == 0 || line.TakeWhile(char.IsWhiteSpace).Count() < 2)
            {
                continue;
            }

            if (trimmed.StartsWith("sdk:", StringComparison.Ordinal) ||
                trimmed.StartsWith("path:", StringComparison.Ordinal) ||
                !trimmed.Contains(':', StringComparison.Ordinal))
            {
                continue;
            }

            var depName = trimmed.Split(':', 2)[0].Trim().ToLowerInvariant();
            if (knownNames.TryGetValue(depName, out var packageName) && packageName != package.Name)
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    // ------------------------------------------------------------------
    // Rust: Cargo.toml
    // ------------------------------------------------------------------
    //
    // Which tables are build-graph edges
    // ----------------------------------
    // A graph edge means "rebuild and re-test the dependent when this
    // changes", so it must cover everything Cargo compiles INTO the crate:
    //
    //   table                                  edge?  why
    //   -------------------------------------  -----  ---------------------------
    //   [dependencies]                         yes    linked into the library
    //   [build-dependencies]                   yes    compiled into build.rs,
    //                                                 which generates or
    //                                                 configures it
    //   [target.<cfg>.dependencies]            yes    linked on that target; CI
    //   [target.<cfg>.build-dependencies]      yes    builds on several hosts,
    //                                                 so the union over every cfg
    //   [dev-dependencies] (every form)        no     tests only; Cargo allows
    //                                                 dev cycles, a graph must not
    //   [patch], [replace], [workspace], ...   no     not a dependency at all
    //
    // `build_dependencies` is Cargo's legacy spelling of `build-dependencies`.
    //
    // Which entry shapes
    // ------------------
    // Both TOML spellings of a path dependency are read:
    //
    //   [dependencies]
    //   logic-gates = { path = "../logic-gates" }          <- inline table
    //   gates = { package = "logic-gates", path = "..." }  <- renamed: "logic-gates"
    //
    //   [dependencies.logic-gates]                         <- sub-table
    //   path = "../logic-gates"
    //
    // The crate name (the `package` rename if present, else the key) is then
    // looked up in the known names; ResolveDependencies collapses duplicates.
    // The line procedure is the cross-implementation contract in the Rust
    // paragraph of code/specs/build-tool-conformance.md; every build-tool
    // front implements the same one (ported here from the Go reference,
    // cargoLinkDependencyNames), and the shared fixture
    // resolution-rust-field-aware pins it.
    //
    // Every character compared below is ASCII. A UTF-16 surrogate is never
    // ASCII, so char-by-char scanning is exact and never splits a character.

    private static IReadOnlyList<string> ParseRustDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var cargoToml = Path.Combine(package.Path, "Cargo.toml");
        if (!File.Exists(cargoToml))
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (var crateName in CargoLinkDependencyNames(File.ReadAllText(cargoToml)))
        {
            if (knownNames.TryGetValue(crateName, out var packageName))
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    // The table names whose path entries link into, or build, the crate.
    // They are compared exactly: TOML keys are case-sensitive, so
    // `[Dependencies]` is some other table.
    private static readonly HashSet<string> CargoLinkTableNames = new(StringComparer.Ordinal)
    {
        "dependencies",
        "build-dependencies",
        "build_dependencies",
    };

    // How the lines under the current header are read.
    private enum CargoLinkTableKind
    {
        Ignored, // not a link table: its lines are skipped
        Inline, // [D] or [target.C.D]: one `name = { ... }` entry per line
        Sub, // [D.N] or [target.C.D.N]: the keys of the one entry N
    }

    // Returns the ASCII-lowercased crate names of every path dependency in a
    // manifest's link tables, in manifest order, duplicates included (the
    // caller collapses them).
    //
    // It is one pass over the lines with a three-state machine. Every header
    // line — even a malformed one, or an array of tables — ends the current
    // table, and so does the end of the file; a sub-table's entry is complete
    // only then, because its `path` and `package` keys may come in any order.
    //
    // One inline entry may cover several lines. TOML 1.0 lets an ARRAY
    // inside an inline table span lines, and the repository writes exactly
    // that:
    //
    //   coding_adventures_vault_pm_cli = { path = "../vault-pm-cli", features = [
    //       "crash-injection",
    //   ] }
    //
    // So while the entry's value still has an unclosed `{` or `[`, the next
    // lines are joined onto it with one space (and are not looked at as
    // headers or entries). If the file ends first, the entry contributes
    // nothing. The brackets are counted over the joined value as one text —
    // a string left open at the end of one line continues after the joining
    // space — but the joined value is never rescanned: a TomlBracketScanner
    // carries its state from line to line and the pieces are joined once, so
    // the join is linear in the entry's length.
    internal static List<string> CargoLinkDependencyNames(string text)
    {
        if (text.StartsWith('﻿'))
        {
            text = text[1..]; // a leading byte-order mark
        }

        // Step 1 of the contract: split at LF, drop ONE trailing CR, strip
        // the comment outside strings, trim spaces and tabs.
        var lines = text.Split('\n');
        static string CleanLine(string raw) =>
            TrimTomlBlank(StripTomlLineComment(raw.EndsWith('\r') ? raw[..^1] : raw));

        var names = new List<string>();
        var kind = CargoLinkTableKind.Ignored;
        string subKey = string.Empty;
        string? subPath = null;
        string? subPackage = null;

        // A sub-table is a candidate only once it ends, when `path` was set;
        // it is named by its `package` rename, else by its key N.
        void FinishTable()
        {
            if (kind == CargoLinkTableKind.Sub && subPath is not null)
            {
                names.Add(AsciiLower(subPackage ?? subKey));
            }
        }

        for (var index = 0; index < lines.Length; index++)
        {
            var line = CleanLine(lines[index]);
            if (line.StartsWith('[') && line.EndsWith(']'))
            {
                FinishTable();
                (kind, subKey) = ClassifyCargoLinkHeader(line);
                subPath = null;
                subPackage = null;
                continue;
            }

            var equals = IndexTomlOutsideStrings(line, '=');
            if (equals < 0)
            {
                continue;
            }

            switch (kind)
            {
                case CargoLinkTableKind.Inline:
                    {
                        // The pieces are collected and joined once, and the
                        // scanner carries its state from piece to piece, so
                        // the join is linear.
                        var value = TrimTomlBlank(line[(equals + 1)..]);
                        var complete = true;
                        if (value.StartsWith('{'))
                        {
                            var scanner = new TomlBracketScanner();
                            scanner.Feed(value);
                            if (scanner.Depth > 0)
                            {
                                var pieces = new List<string> { value };
                                complete = false;
                                while (!complete && index + 1 < lines.Length)
                                {
                                    index++;
                                    var piece = CleanLine(lines[index]);
                                    scanner.Feed(" ");
                                    scanner.Feed(piece);
                                    pieces.Add(piece);
                                    complete = scanner.Depth <= 0;
                                }

                                // If the file ended inside the value, there is no entry.
                                value = string.Join(' ', pieces);
                            }
                        }

                        if (complete && CargoPathDependencyName(line[..equals], value) is { } crateName)
                        {
                            names.Add(crateName);
                        }

                        break;
                    }

                case CargoLinkTableKind.Sub:
                    {
                        // Only the keys `path` and `package` matter, bare or
                        // quoted (`"path" = ...` is the same key); the first
                        // occurrence of each wins. `version`, `features`,
                        // `optional` ... are ignored, and so is `Path`: TOML
                        // keys are case-sensitive.
                        if (TomlSingleString(line[(equals + 1)..]) is not { } value)
                        {
                            break;
                        }

                        switch (TomlKeySegment(line[..equals]))
                        {
                            case "path":
                                subPath ??= value;
                                break;
                            case "package":
                                subPackage ??= value;
                                break;
                        }

                        break;
                    }
            }
        }

        FinishTable();
        return names;
    }

    // Decides how to read the lines under a header line (already cleaned,
    // starting with `[` and ending with `]`). For a sub-table it also returns
    // the dependency key N.
    //
    // The header is split into dotted-key segments at every `.` OUTSIDE a
    // string, and each segment is decoded to its value. That is what makes a
    // cfg header one segment however much punctuation it quotes:
    //
    //   [target.'cfg(any(target_os = "linux", windows))'.dependencies]
    //    target  C (one quoted segment)                    D
    //
    //   [target."thumbv8m.main-none-eabihf".dependencies.pi]  -> sub-table "pi"
    //   [target.x86_64-unknown-linux-gnu.build-dependencies]  -> bare triple
    //   ["dependencies"]                                      -> same as [dependencies]
    //
    // Segment lists that are not exactly one of [D], [D.N], [target.C.D] or
    // [target.C.D.N] — and malformed headers — are ignored tables.
    private static (CargoLinkTableKind Kind, string SubKey) ClassifyCargoLinkHeader(string line)
    {
        if (line.StartsWith("[[", StringComparison.Ordinal))
        {
            return (CargoLinkTableKind.Ignored, string.Empty); // array of tables, e.g. [[bin]]
        }

        var segments = new List<string>();
        foreach (var raw in SplitTomlOutsideStrings(line[1..^1], '.', nested: false))
        {
            if (TomlKeySegment(raw) is not { } segment)
            {
                return (CargoLinkTableKind.Ignored, string.Empty);
            }

            segments.Add(segment);
        }

        if (segments.Count >= 3 && segments[0] == "target")
        {
            segments.RemoveRange(0, 2); // drop `target` and the cfg, whatever it is
        }

        return segments switch
        {
            [var table] when CargoLinkTableNames.Contains(table) => (CargoLinkTableKind.Inline, string.Empty),
            [var table, var key] when CargoLinkTableNames.Contains(table) => (CargoLinkTableKind.Sub, key),
            _ => (CargoLinkTableKind.Ignored, string.Empty),
        };
    }

    // Returns the crate a completed inline-table entry `key = value` names
    // when it is a path dependency — the only kind that can point at a
    // repository package — or null. The key is the crate name unless the
    // inline table renames it with `package = "..."`:
    //
    //   logic-gates = { path = "../logic-gates" }                    -> logic-gates
    //   gates = { package = "logic-gates", path = "../logic-gates" } -> logic-gates
    //   serde = "1"                                                  -> not a path dep
    //   x = { version = "1", features = ["path"] }                   -> not a path dep
    //   foo.path = "../foo"                                          -> dotted key: no
    //
    // Fields are split at commas outside strings AND outside nested `[...]`
    // or `{...}`, so a `features` array cannot leak a fake field and a nested
    // table's `path` is not the entry's. A field key is decoded like an
    // entry key, so `"path"` and `'path'` are the key `path` (TOML, and so
    // Cargo, read them that way); the decoded key must then be exactly
    // `path` or `package` (Cargo ignores `Package`, so it must not count as a
    // rename; escapes are not decoded):
    //
    //   a = { "path" = "../a" }                 -> a
    //   x = { 'package' = "a", path = "../a" }  -> a
    //   a = { "Path" = "../a" }                 -> not a path dep (case-sensitive)
    //   a = { path.x = "../a" }                 -> not a path dep (dotted field key)
    private static string? CargoPathDependencyName(string key, string value)
    {
        if (TomlKeySegment(key) is not { } crateName)
        {
            return null;
        }

        value = TrimTomlBlank(value);
        if (value.Length < 2 || value[0] != '{' || value[^1] != '}')
        {
            return null;
        }

        string? path = null;
        string? packageName = null;
        foreach (var field in SplitTomlOutsideStrings(value[1..^1], ',', nested: true))
        {
            var equals = IndexTomlOutsideStrings(field, '=');
            if (equals < 0 || TomlSingleString(field[(equals + 1)..]) is not { } fieldValue)
            {
                continue;
            }

            // A dotted or malformed field key is no key at all (null).
            switch (TomlKeySegment(field[..equals]))
            {
                case "path":
                    path ??= fieldValue;
                    break;
                case "package":
                    packageName ??= fieldValue;
                    break;
            }
        }

        return path is null ? null : AsciiLower(packageName ?? crateName);
    }

    // Lowercases A-Z only, as the contract says (ToLowerInvariant would also
    // fold non-ASCII letters).
    private static string AsciiLower(string value) =>
        string.Create(value.Length, value, static (span, source) =>
        {
            for (var index = 0; index < source.Length; index++)
            {
                span[index] = char.IsAsciiLetterUpper(source[index]) ? (char)(source[index] + 32) : source[index];
            }
        });

    // Trims spaces and tabs only — the contract's notion of blank.
    private static string TrimTomlBlank(string value) => value.Trim(' ', '\t');

    // Returns the index just past the string that opens at value[start] (a
    // `"` or `'`), or -1 if it is not closed on this line. In a basic "..."
    // string a backslash makes the next character part of the string, so
    // `\"` does not end it; a literal '...' string has no escapes.
    private static int TomlStringEnd(string value, int start)
    {
        var quote = value[start];
        for (var index = start + 1; index < value.Length; index++)
        {
            if (quote == '"' && value[index] == '\\')
            {
                index++;
            }
            else if (value[index] == quote)
            {
                return index + 1;
            }
        }

        return -1;
    }

    // Removes a TOML comment: everything from the first `#` outside a
    // string. An unclosed string runs to the end of the line.
    private static string StripTomlLineComment(string line)
    {
        for (var index = 0; index < line.Length; index++)
        {
            switch (line[index])
            {
                case '"' or '\'':
                    var end = TomlStringEnd(line, index);
                    if (end < 0)
                    {
                        return line;
                    }

                    index = end - 1;
                    break;
                case '#':
                    return line[..index];
            }
        }

        return line;
    }

    // Returns the index of the first target character outside every string,
    // or -1 (also when a string is left unclosed before it).
    private static int IndexTomlOutsideStrings(string value, char target)
    {
        for (var index = 0; index < value.Length; index++)
        {
            var character = value[index];
            if (character is '"' or '\'')
            {
                var end = TomlStringEnd(value, index);
                if (end < 0)
                {
                    return -1;
                }

                index = end - 1;
            }
            else if (character == target)
            {
                return index;
            }
        }

        return -1;
    }

    // Counts the `{` and `[` outside strings that are not closed again, over
    // text fed in pieces. Feeding "ab" and then "cd" leaves exactly the
    // state feeding "abcd" would, because the scanner keeps what a rescan of
    // the joined text would have to rediscover: whether it is inside a
    // string (and which delimiter closes it), and whether the previous
    // character was a backslash escaping the next one in a basic string. So
    // a string still open at the end of one line continues after the
    // joining space, as it does in the joined value:
    //
    //   Feed("{ x = \"q\\")   depth 1, inside "...", escape pending
    //   Feed(" ")              the space is escaped: still inside the string
    //   Feed("\", p = 1 }")    the string closes, `}` closes the table: 0
    //
    // Depth zero (or less) means the value is complete. Carrying this state
    // is what keeps the continuation join linear: the reader used to rescan
    // the whole growing value for every appended line, which is quadratic.
    private sealed class TomlBracketScanner
    {
        private char _quote; // the delimiter of the string being scanned, or '\0'
        private bool _escape; // the previous character was a backslash in "..."

        public int Depth { get; private set; }

        public void Feed(string text)
        {
            foreach (var character in text)
            {
                if (_escape)
                {
                    _escape = false;
                }
                else if (_quote != '\0')
                {
                    if (_quote == '"' && character == '\\')
                    {
                        _escape = true;
                    }
                    else if (character == _quote)
                    {
                        _quote = '\0';
                    }
                }
                else if (character is '"' or '\'')
                {
                    _quote = character;
                }
                else if (character is '{' or '[')
                {
                    Depth++;
                }
                else if (character is '}' or ']')
                {
                    Depth--;
                }
            }
        }
    }

    // Splits value at every separator outside strings. With nested set, a
    // separator inside `[...]` or `{...}` does not split either. An unclosed
    // string makes the rest of value the last part.
    private static List<string> SplitTomlOutsideStrings(string value, char separator, bool nested)
    {
        var parts = new List<string>();
        int start = 0, depth = 0;
        for (var index = 0; index < value.Length; index++)
        {
            var character = value[index];
            if (character is '"' or '\'')
            {
                var end = TomlStringEnd(value, index);
                if (end < 0)
                {
                    parts.Add(value[start..]);
                    return parts;
                }

                index = end - 1;
            }
            else if (nested && character is '[' or '{')
            {
                depth++;
            }
            else if (nested && character is ']' or '}')
            {
                depth--;
            }
            else if (character == separator && depth == 0)
            {
                parts.Add(value[start..index]);
                start = index + 1;
            }
        }

        parts.Add(value[start..]);
        return parts;
    }

    // Decodes one key or header segment: a bare key (ASCII letters, digits,
    // `_`, `-`), or exactly one complete string, whose value is the text
    // between its quotes taken verbatim (escapes are not decoded). Anything
    // else — empty, dotted, or text around a string — is null.
    private static string? TomlKeySegment(string raw)
    {
        var segment = TrimTomlBlank(raw);
        if (segment.Length == 0)
        {
            return null;
        }

        if (segment[0] is '"' or '\'')
        {
            return TomlStringEnd(segment, 0) == segment.Length ? segment[1..^1] : null;
        }

        foreach (var character in segment)
        {
            if (!char.IsAsciiLetterOrDigit(character) && character is not ('_' or '-'))
            {
                return null;
            }
        }

        return segment;
    }

    // Returns the content of a value that is exactly one complete, non-empty
    // string (after trimming), as `path` and `package` require, or null.
    // `"1"` is one; `"a" "b"`, `1`, `""` and `["x"]` are not.
    private static string? TomlSingleString(string raw)
    {
        var value = TrimTomlBlank(raw);
        if (value.Length == 0 || value[0] is not ('"' or '\'') || TomlStringEnd(value, 0) != value.Length)
        {
            return null;
        }

        var content = value[1..^1];
        return content.Length == 0 ? null : content;
    }

    private static IReadOnlyList<string> ParseElixirDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var mixExs = Path.Combine(package.Path, "mix.exs");
        if (!File.Exists(mixExs))
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (Match match in Regex.Matches(File.ReadAllText(mixExs), @"\{:([a-z0-9_]+),\s*path:\s*""[^""]+""", RegexOptions.IgnoreCase))
        {
            var appName = match.Groups[1].Value.Trim().ToLowerInvariant();
            if (knownNames.TryGetValue(appName, out var packageName))
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseLuaDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var rockspec = Directory
            .EnumerateFiles(package.Path, "*.rockspec", SearchOption.TopDirectoryOnly)
            .FirstOrDefault();
        if (rockspec is null)
        {
            return [];
        }

        var dependencies = new List<string>();
        var inDeps = false;
        foreach (var line in File.ReadLines(rockspec))
        {
            var trimmed = line.Trim();
            if (!inDeps)
            {
                if (trimmed.Contains("dependencies", StringComparison.Ordinal) &&
                    trimmed.Contains('=', StringComparison.Ordinal) &&
                    trimmed.Contains('{', StringComparison.Ordinal))
                {
                    inDeps = true;
                }
            }

            if (!inDeps)
            {
                continue;
            }

            foreach (Match match in Regex.Matches(trimmed, @"""([^""]+)"""))
            {
                var depName = Regex.Split(match.Groups[1].Value, @"[>=<!~\s]")[0].Trim().ToLowerInvariant();
                if (knownNames.TryGetValue(depName, out var packageName))
                {
                    dependencies.Add(packageName);
                }
            }

            if (trimmed.Contains('}', StringComparison.Ordinal))
            {
                break;
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParsePerlDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var cpanfile = Path.Combine(package.Path, "cpanfile");
        if (!File.Exists(cpanfile))
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (var line in File.ReadLines(cpanfile))
        {
            var trimmed = line.Trim();
            if (trimmed.Length == 0 || trimmed.StartsWith('#'))
            {
                continue;
            }

            var match = Regex.Match(trimmed, @"requires\s+['""]coding-adventures-([^'""]+)['""]");
            if (!match.Success)
            {
                continue;
            }

            var depName = $"coding-adventures-{match.Groups[1].Value.Trim().ToLowerInvariant()}";
            if (knownNames.TryGetValue(depName, out var packageName))
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseSwiftDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var manifest = Path.Combine(package.Path, "Package.swift");
        if (!File.Exists(manifest))
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (var line in File.ReadLines(manifest))
        {
            var trimmed = line.Trim();
            if (trimmed.Length == 0 || trimmed.StartsWith("//", StringComparison.Ordinal))
            {
                continue;
            }

            var match = Regex.Match(trimmed, @"\.package\s*\(\s*path\s*:\s*""([^""]+)""");
            if (!match.Success)
            {
                continue;
            }

            var cleaned = Path.GetFullPath(Path.Combine(package.Path, match.Groups[1].Value));
            var depDir = Path.GetFileName(cleaned).ToLowerInvariant();
            if (depDir is "." or "..")
            {
                continue;
            }

            if (knownNames.TryGetValue(depDir, out var packageName))
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseHaskellDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var cabalFile = Directory
            .EnumerateFiles(package.Path, "*.cabal", SearchOption.TopDirectoryOnly)
            .FirstOrDefault();
        if (cabalFile is null)
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (Match match in Regex.Matches(File.ReadAllText(cabalFile), @"coding-adventures-([a-z0-9-]+)", RegexOptions.IgnoreCase))
        {
            var depName = $"coding-adventures-{match.Groups[1].Value.Trim().ToLowerInvariant()}";
            if (knownNames.TryGetValue(depName, out var packageName) && packageName != package.Name)
            {
                dependencies.Add(packageName);
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseDotnetDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var projectFiles = Directory
            .EnumerateFiles(package.Path, "*.*proj", SearchOption.TopDirectoryOnly)
            .Where(path => path.EndsWith(".csproj", StringComparison.Ordinal) || path.EndsWith(".fsproj", StringComparison.Ordinal))
            .ToArray();

        var dependencies = new List<string>();
        foreach (var projectFile in projectFiles)
        {
            foreach (Match match in Regex.Matches(
                         File.ReadAllText(projectFile),
                         @"<ProjectReference\s+Include\s*=\s*""\.\.[\\/](?<dep>[^/\\\""]+)[\\/][^\""]*""",
                         RegexOptions.IgnoreCase))
            {
                var depDir = match.Groups["dep"].Value.Trim().ToLowerInvariant();
                if (depDir.Contains('/') || depDir.Contains('\\') || depDir == "..")
                {
                    continue;
                }

                if (knownNames.TryGetValue(depDir, out var packageName))
                {
                    dependencies.Add(packageName);
                }
            }
        }

        return dependencies;
    }

    private static IReadOnlyList<string> ParseGradleDeps(PackageSpec package, Dictionary<string, string> knownNames)
    {
        var settingsFile = Path.Combine(package.Path, "settings.gradle.kts");
        if (!File.Exists(settingsFile))
        {
            return [];
        }

        var dependencies = new List<string>();
        foreach (var line in File.ReadLines(settingsFile))
        {
            var trimmed = line.Trim();
            if (trimmed.Length == 0 || trimmed.StartsWith("//", StringComparison.Ordinal))
            {
                continue;
            }

            foreach (Match match in Regex.Matches(trimmed, @"includeBuild\s*\(\s*""\.\./([^""]+)""\s*\)"))
            {
                var depDir = match.Groups[1].Value.Trim().ToLowerInvariant();
                if (depDir.Contains('/') || depDir.Contains('\\') || depDir == "..")
                {
                    continue;
                }

                if (knownNames.TryGetValue(depDir, out var packageName))
                {
                    dependencies.Add(packageName);
                }
            }
        }

        return dependencies;
    }
}

public static class GitDiff
{
    // Change detection asks git one question: which paths differ between the
    // base and HEAD? Three arguments make the answer trustworthy.
    //
    //   -z            Ends each path with a NUL byte and prints its bytes
    //                 untouched. Without it git wraps any path holding
    //                 non-ASCII bytes, '"', '\' or a control character in
    //                 quotes and C-escapes it. Such a string starts with a
    //                 quote, matches no package prefix, and the package is
    //                 silently skipped.
    //   --no-renames  Lists a rename as its old path and its new path, so the
    //                 package a file left is rebuilt as well as the one it
    //                 joined.
    //   --            Ends the revisions. Without it, a committed file named
    //                 like a revision makes git refuse to answer.
    //
    // The three-dot form (changes since the merge base) is tried first, then
    // the two-dot form.
    public static IReadOnlyList<string> GetChangedFiles(string repoRoot, string diffBase = "origin/main")
    {
        string[] command = ["diff", "--no-renames", "--name-only", "-z"];
        string[][] revisionForms = [[$"{diffBase}...HEAD"], [diffBase, "HEAD"]];
        foreach (var revisions in revisionForms)
        {
            var result = ProcessRunner.RunProcess("git", [.. command, .. revisions, "--"], repoRoot);
            if (result.ReturnCode == 0)
            {
                return ParseNulPaths(result.Stdout);
            }
        }

        return [];
    }

    // Split NUL-terminated git output into paths:
    //
    //   "a/x.cs\0b/y.cs\0"  ->  ["a/x.cs", "b/y.cs"]
    //
    // Nothing is trimmed: spaces and newlines are legal parts of a file name.
    // Output that does not end in NUL was cut short. A partial list would
    // silently skip packages, so it is treated like a failed diff.
    internal static IReadOnlyList<string> ParseNulPaths(string output) =>
        output.EndsWith('\0')
            ? output.Split('\0', StringSplitOptions.RemoveEmptyEntries)
            : [];

    public static HashSet<string> MapFilesToPackages(
        IEnumerable<string> changedFiles,
        IReadOnlyList<PackageSpec> packages,
        string repoRoot)
    {
        var packagePaths = packages
            .Select(package => new
            {
                Package = package,
                RelativePath = Path.GetRelativePath(repoRoot, package.Path).Replace('\\', '/'),
            })
            .OrderByDescending(entry => entry.RelativePath.Length)
            .ToArray();

        var changed = new HashSet<string>(StringComparer.Ordinal);
        foreach (var file in changedFiles)
        {
            var normalizedFile = file.Replace('\\', '/');
            foreach (var entry in packagePaths)
            {
                if (Hasher.BoundaryInputAppliesTo(normalizedFile, entry.RelativePath))
                {
                    changed.Add(entry.Package.Name);
                }
            }
            foreach (var entry in packagePaths)
            {
                if (normalizedFile == entry.RelativePath ||
                    normalizedFile.StartsWith(entry.RelativePath + "/", StringComparison.Ordinal))
                {
                    changed.Add(entry.Package.Name);
                    break;
                }
            }
        }

        return changed;
    }
}

public sealed class BuildCache
{
    private readonly Dictionary<string, CacheEntry> _entries = new(StringComparer.Ordinal);
    private static readonly JsonSerializerOptions JsonOptions = new() { WriteIndented = true };

    public IReadOnlyDictionary<string, CacheEntry> Entries =>
        new Dictionary<string, CacheEntry>(_entries, StringComparer.Ordinal);

    public void Load(string filePath)
    {
        _entries.Clear();
        if (!File.Exists(filePath))
        {
            return;
        }

        try
        {
            using var document = JsonDocument.Parse(File.ReadAllText(filePath));
            foreach (var property in document.RootElement.EnumerateObject())
            {
                var entry = property.Value;
                if (entry.TryGetProperty("package_hash", out var packageHash) &&
                    entry.TryGetProperty("deps_hash", out var depsHash) &&
                    entry.TryGetProperty("last_built", out var lastBuilt) &&
                    entry.TryGetProperty("status", out var status) &&
                    packageHash.ValueKind == JsonValueKind.String &&
                    depsHash.ValueKind == JsonValueKind.String &&
                    lastBuilt.ValueKind == JsonValueKind.String &&
                    status.ValueKind == JsonValueKind.String)
                {
                    _entries[property.Name] = new CacheEntry(
                        packageHash.GetString() ?? string.Empty,
                        depsHash.GetString() ?? string.Empty,
                        lastBuilt.GetString() ?? string.Empty,
                        status.GetString() ?? string.Empty);
                }
            }
        }
        catch
        {
            _entries.Clear();
        }
    }

    public void Save(string filePath)
    {
        var payload = _entries
            .OrderBy(entry => entry.Key, StringComparer.Ordinal)
            .ToDictionary(
                entry => entry.Key,
                entry => new Dictionary<string, string>(StringComparer.Ordinal)
                {
                    ["package_hash"] = entry.Value.PackageHash,
                    ["deps_hash"] = entry.Value.DepsHash,
                    ["last_built"] = entry.Value.LastBuilt,
                    ["status"] = entry.Value.Status,
                },
                StringComparer.Ordinal);

        Directory.CreateDirectory(Path.GetDirectoryName(filePath) ?? ".");
        var tempPath = filePath + ".tmp";
        File.WriteAllText(tempPath, JsonSerializer.Serialize(payload, JsonOptions) + Environment.NewLine);
        File.Move(tempPath, filePath, overwrite: true);
    }

    public bool NeedsBuild(string packageName, string packageHash, string depsHash)
    {
        if (!_entries.TryGetValue(packageName, out var entry))
        {
            return true;
        }

        return entry.Status == "failed" ||
               entry.PackageHash != packageHash ||
               entry.DepsHash != depsHash;
    }

    public void Record(string packageName, string packageHash, string depsHash, string status)
    {
        _entries[packageName] = new CacheEntry(
            packageHash,
            depsHash,
            DateTimeOffset.UtcNow.ToString("O"),
            status);
    }
}

public static partial class Hasher
{
    public static string HashDependencies(
        string packageName,
        DirectedGraph graph,
        IReadOnlyDictionary<string, string> packageHashes)
    {
        var parts = graph.TransitiveDependencies(packageName)
            .OrderBy(name => name, StringComparer.Ordinal)
            .Select(name => packageHashes.TryGetValue(name, out var hash) ? hash : string.Empty);
        var combined = string.Join('\n', parts);
        using var sha256 = SHA256.Create();
        return Convert.ToHexString(sha256.ComputeHash(Encoding.UTF8.GetBytes(combined))).ToLowerInvariant();
    }
}

public static class Reporter
{
    public static string FormatDuration(double seconds) =>
        seconds < 0.01 ? "-" : $"{seconds:0.0}s";

    public static string FormatReport(IReadOnlyDictionary<string, BuildResult> results)
    {
        var lines = new List<string> { string.Empty, "Build Report", "============" };
        if (results.Count == 0)
        {
            lines.Add("No packages processed.");
            return string.Join(Environment.NewLine, lines) + Environment.NewLine;
        }

        var maxNameLength = Math.Max("Package".Length, results.Keys.Max(name => name.Length));
        lines.Add($"{"Package".PadRight(maxNameLength)}   {"Status".PadRight(12)} Duration");

        foreach (var name in results.Keys.OrderBy(value => value, StringComparer.Ordinal))
        {
            var result = results[name];
            var duration = result.Status == "dep-skipped"
                ? "- (dep failed)"
                : FormatDuration(result.Duration);
            lines.Add($"{name.PadRight(maxNameLength)}   {result.Status.ToUpperInvariant().PadRight(12)} {duration}");
        }

        var total = results.Count;
        var built = results.Values.Count(result => result.Status == "built");
        var skipped = results.Values.Count(result => result.Status == "skipped");
        var failed = results.Values.Count(result => result.Status == "failed");
        var depSkipped = results.Values.Count(result => result.Status == "dep-skipped");
        var wouldBuild = results.Values.Count(result => result.Status == "would-build");

        var summary = new StringBuilder().Append($"{Environment.NewLine}Total: {total} packages");
        if (built > 0) summary.Append($" | {built} built");
        if (skipped > 0) summary.Append($" | {skipped} skipped");
        if (failed > 0) summary.Append($" | {failed} failed");
        if (depSkipped > 0) summary.Append($" | {depSkipped} dep-skipped");
        if (wouldBuild > 0) summary.Append($" | {wouldBuild} would-build");
        lines.Add(summary.ToString());

        return string.Join(Environment.NewLine, lines) + Environment.NewLine;
    }

    public static void PrintReport(IReadOnlyDictionary<string, BuildResult> results) =>
        Console.Write(FormatReport(results));
}

public static class PlanFile
{
    public const int CurrentSchemaVersion = 1;

    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        WriteIndented = true,
    };

    public static void Write(BuildPlan plan, string filePath)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(filePath) ?? ".");
        File.WriteAllText(filePath, JsonSerializer.Serialize(plan, JsonOptions) + Environment.NewLine);
    }

    public static BuildPlan Read(string filePath)
    {
        var plan = JsonSerializer.Deserialize<BuildPlan>(File.ReadAllText(filePath), JsonOptions)
                   ?? throw new InvalidOperationException($"Invalid plan file: {filePath}");
        if (plan.SchemaVersion != CurrentSchemaVersion)
        {
            throw new InvalidOperationException(
                $"Plan file {filePath}: schema_version is {plan.SchemaVersion}, expected {CurrentSchemaVersion}");
        }

        return plan;
    }
}

public sealed class CiWorkflowChange
{
    public HashSet<string> Toolchains { get; init; } = new(StringComparer.Ordinal);
    public bool RequiresFullRebuild { get; init; }
}

public static class CiWorkflow
{
    public const string WorkflowPath = ".github/workflows/ci.yml";

    private static readonly Dictionary<string, string[]> ToolchainMarkers = new(StringComparer.Ordinal)
    {
        ["python"] = ["needs_python", "setup-python", "python-version", "setup-uv", "pytest"],
        ["ruby"] = ["needs_ruby", "setup-ruby", "ruby-version", "bundler"],
        ["go"] = ["needs_go", "setup-go", "go-version"],
        ["typescript"] = ["needs_typescript", "setup-node", "node-version", "vitest"],
        ["rust"] = ["needs_rust", "rust-toolchain", "cargo", "rustc", "tarpaulin"],
        ["elixir"] = ["needs_elixir", "setup-beam", "elixir-version", "otp-version"],
        ["lua"] = ["needs_lua", "gh-actions-lua", "gh-actions-luarocks", "luarocks"],
        ["perl"] = ["needs_perl", "cpanm", "perl --version"],
        ["swift"] = ["needs_swift", "swift --version"],
        ["dart"] = ["needs_dart", "setup-dart", "dart --version"],
        ["java"] = ["needs_java", "setup-java", "java-version", "gradle"],
        ["kotlin"] = ["needs_kotlin", "setup-java", "gradle"],
        ["haskell"] = ["needs_haskell", "haskell-actions/setup", "ghc-version", "cabal-version"],
        ["dotnet"] = ["needs_dotnet", "setup-dotnet", "dotnet-version", "dotnet --version"],
    };

    private static readonly string[] UnsafeMarkers =
    [
        "./build-tool",
        "build-tool.exe",
        "-detect-languages",
        "-emit-plan",
        "-force",
        "-plan-file",
        "-validate-build-files",
        "actions/checkout",
        "build-plan",
        "cancel-in-progress:",
        "concurrency:",
        "diff-base",
        "download-artifact",
        "matrix:",
        "permissions:",
        "runs-on:",
        "strategy:",
        "upload-artifact",
    ];

    public static CiWorkflowChange AnalyzeChanges(string repoRoot, string diffBase) =>
        AnalyzePatch(GetFileDiff(repoRoot, diffBase, WorkflowPath));

    public static CiWorkflowChange AnalyzePatch(string patch)
    {
        var toolchains = new HashSet<string>(StringComparer.Ordinal);
        var hunk = new List<string>();

        CiWorkflowChange? Flush()
        {
            var classification = ClassifyHunk(hunk);
            hunk.Clear();
            if (classification.RequiresFullRebuild)
            {
                return classification;
            }

            foreach (var toolchain in classification.Toolchains)
            {
                toolchains.Add(toolchain);
            }

            return null;
        }

        foreach (var line in patch.Split('\n'))
        {
            if (line.StartsWith("@@", StringComparison.Ordinal))
            {
                var result = Flush();
                if (result is not null)
                {
                    return result;
                }

                continue;
            }

            if (line.StartsWith("diff --git ", StringComparison.Ordinal) ||
                line.StartsWith("index ", StringComparison.Ordinal) ||
                line.StartsWith("--- ", StringComparison.Ordinal) ||
                line.StartsWith("+++ ", StringComparison.Ordinal))
            {
                continue;
            }

            hunk.Add(line);
        }

        return Flush() ?? new CiWorkflowChange { Toolchains = toolchains, RequiresFullRebuild = false };
    }

    public static IReadOnlyList<string> SortedToolchains(HashSet<string> toolchains) =>
        toolchains.OrderBy(value => value, StringComparer.Ordinal).ToArray();

    private static CiWorkflowChange ClassifyHunk(IReadOnlyList<string> lines)
    {
        var hunkToolchains = new HashSet<string>(StringComparer.Ordinal);
        var changedToolchains = new HashSet<string>(StringComparer.Ordinal);
        var changedLines = new List<string>();

        foreach (var line in lines)
        {
            if (line.Length == 0 || !IsDiffLine(line))
            {
                continue;
            }

            var content = line[1..].Trim();
            foreach (var toolchain in DetectToolchains(content))
            {
                hunkToolchains.Add(toolchain);
            }

            if (!IsChangedLine(line) || content.Length == 0 || content.StartsWith('#'))
            {
                continue;
            }

            changedLines.Add(content);
            foreach (var toolchain in DetectToolchains(content))
            {
                changedToolchains.Add(toolchain);
            }
        }

        if (changedLines.Count == 0)
        {
            return new CiWorkflowChange();
        }

        var resolvedToolchains = changedToolchains.Count > 0
            ? changedToolchains
            : hunkToolchains.Count == 1
                ? hunkToolchains
                : [];
        if (resolvedToolchains.Count == 0)
        {
            return new CiWorkflowChange { RequiresFullRebuild = true };
        }

        foreach (var content in changedLines)
        {
            if (UnsafeMarkers.Any(marker => content.Contains(marker, StringComparison.OrdinalIgnoreCase)))
            {
                return new CiWorkflowChange { RequiresFullRebuild = true };
            }

            if (DetectToolchains(content).Count > 0 || IsToolchainScopedStructuralLine(content))
            {
                continue;
            }

            return new CiWorkflowChange { RequiresFullRebuild = true };
        }

        return new CiWorkflowChange { Toolchains = resolvedToolchains, RequiresFullRebuild = false };
    }

    private static HashSet<string> DetectToolchains(string content)
    {
        var normalized = content.ToLowerInvariant();
        var found = new HashSet<string>(StringComparer.Ordinal);
        foreach (var (toolchain, markers) in ToolchainMarkers)
        {
            if (markers.Any(marker => normalized.Contains(marker, StringComparison.Ordinal)))
            {
                found.Add(toolchain);
            }
        }

        return found;
    }

    private static bool IsToolchainScopedStructuralLine(string content)
    {
        foreach (var prefix in new[]
                 { "if:", "run:", "shell:", "with:", "env:", "{", "}", "else", "fi", "then", "printf ", "echo ", "curl ", "powershell ", "call ", "cd " })
        {
            if (content.StartsWith(prefix, StringComparison.Ordinal))
            {
                return true;
            }
        }

        return false;
    }

    private static bool IsDiffLine(string line) => line.StartsWith(' ') || IsChangedLine(line);

    private static bool IsChangedLine(string line) => line.StartsWith('+') || line.StartsWith('-');

    private static string GetFileDiff(string repoRoot, string diffBase, string relativePath)
    {
        foreach (var arguments in new[]
                 {
                     $"diff --unified=0 {diffBase}...HEAD -- {relativePath}",
                     $"diff --unified=0 {diffBase} HEAD -- {relativePath}",
                 })
        {
            var result = ProcessRunner.RunProcess("git", arguments, repoRoot, useShell: false);
            if (result.ReturnCode == 0)
            {
                return result.Stdout;
            }
        }

        return string.Empty;
    }
}

public sealed record OrphanManifest(
    string Path,
    string Kind);

public sealed record OrphanBuildFile(
    string Path,
    string State);

public sealed record OrphanExemption(
    int Line,
    string Kind,
    string Path,
    string Reason);

public sealed record OrphanCrateSnapshot(
    IReadOnlyList<string> Directories,
    IReadOnlyList<OrphanManifest> Manifests,
    IReadOnlyList<OrphanBuildFile> BuildFiles,
    IReadOnlyList<OrphanExemption> Exemptions);

public sealed record OrphanCrateDiagnosticDetails(
    [property: JsonPropertyName("build_path")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    string? BuildPath = null,
    [property: JsonPropertyName("manifest_kind")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    string? ManifestKind = null,
    [property: JsonPropertyName("entry_path")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    string? EntryPath = null,
    [property: JsonPropertyName("kind")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    string? Kind = null,
    [property: JsonPropertyName("line")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    int? Line = null,
    [property: JsonPropertyName("problem")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    string? Problem = null);

public sealed record OrphanCrateDiagnostic(
    [property: JsonPropertyName("code")] string Code,
    [property: JsonPropertyName("severity")] string Severity,
    [property: JsonPropertyName("path")] string Path,
    [property: JsonPropertyName("details")] OrphanCrateDiagnosticDetails Details);

public sealed record OrphanCrateValidationResult(
    [property: JsonPropertyName("diagnostics")]
    IReadOnlyList<OrphanCrateDiagnostic> Diagnostics,
    [property: JsonPropertyName("pending_exemption_count")]
    int PendingExemptionCount);

public sealed record TrackedArtifactEntry(
    int Ordinal,
    string Path,
    string EntryKind);

public sealed record TrackedArtifactDiagnosticDetails(
    [property: JsonPropertyName("ordinal")] int Ordinal,
    [property: JsonPropertyName("entry_kind")] string EntryKind,
    [property: JsonPropertyName("problem")]
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    string? Problem = null);

public sealed record TrackedArtifactDiagnostic(
    [property: JsonPropertyName("code")] string Code,
    [property: JsonPropertyName("severity")] string Severity,
    [property: JsonPropertyName("path")] string Path,
    [property: JsonPropertyName("details")] TrackedArtifactDiagnosticDetails Details);

public static class Validator
{
    public const string TrackedArtifactUnicodeVersion = TrackedArtifactUnicode17.Version;

    private const string OrphanScanRoot = "code";
    private const string OrphanLedgerPath = "code/BUILD-EXEMPTIONS";
    private const string ForbiddenTrackedArtifactComponent = "node_modules";
    private const string RedactedTrackedArtifactPath = "repository";

    private static readonly IReadOnlyDictionary<string, int> OrphanBuildNameRank =
        new Dictionary<string, int>(StringComparer.Ordinal)
        {
            ["BUILD"] = 0,
            ["BUILD_windows"] = 1,
            ["BUILD_mac"] = 2,
            ["BUILD_linux"] = 3,
            ["BUILD_mac_and_linux"] = 4,
        };

    private static readonly HashSet<string> OrphanSkipComponents = new(StringComparer.Ordinal)
    {
        ".git", "target", "node_modules", "vendor", ".venv", "_build",
        "deps", ".build", "dist-newstyle", ".cargo",
    };

    private static readonly IComparer<string> UnicodeScalarOrdinalComparer =
        Comparer<string>.Create(CompareUnicodeScalars);

    private static readonly HashSet<string> WindowsReservedBasenames = new(StringComparer.Ordinal)
    {
        "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        "COM¹", "COM²", "COM³", "LPT¹", "LPT²", "LPT³",
    };

    private static readonly HashSet<string> CiManagedToolchainLanguages = new(StringComparer.Ordinal)
    {
        "python", "ruby", "typescript", "rust", "elixir", "lua", "perl", "java", "kotlin", "haskell", "dart", "dotnet",
    };

    public static string? ValidateBuildContracts(string repoRoot, IReadOnlyList<PackageSpec> packages)
    {
        return ValidateCiFullBuildToolchains(repoRoot, packages);
    }

    public static OrphanCrateValidationResult ValidateOrphanCrateSnapshot(
        OrphanCrateSnapshot snapshot)
    {
        var manifests = snapshot.Manifests
            .Where(manifest => !IsOrphanArtifactPath(manifest.Path))
            .ToArray();
        var directories = snapshot.Directories.ToHashSet(StringComparer.Ordinal);
        var manifestByPath = manifests.ToDictionary(manifest => manifest.Path, StringComparer.Ordinal);
        var coverage = manifests.ToDictionary(
            manifest => manifest.Path,
            manifest => FindCoveringBuild(snapshot.BuildFiles, manifest.Path, "runnable"),
            StringComparer.Ordinal);
        var emptyBuilds = manifests.ToDictionary(
            manifest => manifest.Path,
            manifest => FindCoveringBuild(snapshot.BuildFiles, manifest.Path, "empty"),
            StringComparer.Ordinal);

        var diagnostics = new List<OrphanCrateDiagnostic>();
        var seenExemptionPaths = new HashSet<string>(StringComparer.Ordinal);
        var validExemptions = new List<OrphanExemption>();
        foreach (var exemption in snapshot.Exemptions)
        {
            string? identity = null;
            string? pathProblem = null;
            if (!IsPortableOrphanPath(exemption.Path))
            {
                pathProblem = "PATH_UNSAFE";
            }
            else
            {
                identity = OrphanPathIdentity(exemption.Path);
                if (!IsUnderOrphanScanRoot(exemption.Path))
                {
                    pathProblem = "PATH_OUTSIDE_SCAN";
                }
                else if (IsOrphanArtifactPath(exemption.Path))
                {
                    pathProblem = "PATH_ARTIFACT";
                }
            }

            var duplicate = identity is not null && !seenExemptionPaths.Add(identity);
            var problem = exemption.Kind is not ("EXCLUDED" or "PENDING")
                ? "UNKNOWN_KIND"
                : IsBlankOrphanReason(exemption.Reason)
                    ? "REASON_MISSING"
                    : duplicate
                        ? "DUPLICATE_PATH"
                        : pathProblem;

            if (problem is not null)
            {
                diagnostics.Add(new OrphanCrateDiagnostic(
                    "ORPHAN_EXEMPTION_INVALID",
                    "error",
                    OrphanLedgerPath,
                    new OrphanCrateDiagnosticDetails(
                        Line: exemption.Line,
                        Problem: problem)));
                continue;
            }

            validExemptions.Add(exemption);
        }

        var activeExemptions = new Dictionary<string, OrphanExemption>(StringComparer.Ordinal);
        var pendingExemptionCount = 0;
        foreach (var exemption in validExemptions)
        {
            string? staleProblem = null;
            if (!directories.Contains(exemption.Path))
            {
                staleProblem = "MISSING_DIRECTORY";
            }
            else if (!manifestByPath.ContainsKey(exemption.Path))
            {
                staleProblem = "NO_MANIFEST";
            }
            else if (coverage[exemption.Path] is not null)
            {
                staleProblem = "COVERED";
            }

            if (staleProblem is not null)
            {
                diagnostics.Add(new OrphanCrateDiagnostic(
                    "ORPHAN_EXEMPTION_STALE",
                    "error",
                    OrphanLedgerPath,
                    new OrphanCrateDiagnosticDetails(
                        EntryPath: exemption.Path,
                        Kind: exemption.Kind,
                        Line: exemption.Line,
                        Problem: staleProblem)));
                continue;
            }

            activeExemptions[exemption.Path] = exemption;
            if (string.Equals(exemption.Kind, "PENDING", StringComparison.Ordinal))
            {
                pendingExemptionCount += 1;
            }
        }

        foreach (var manifest in manifests)
        {
            if (coverage[manifest.Path] is not null || activeExemptions.ContainsKey(manifest.Path))
            {
                continue;
            }

            var emptyBuild = emptyBuilds[manifest.Path];
            diagnostics.Add(emptyBuild is null
                ? new OrphanCrateDiagnostic(
                    "ORPHAN_CRATE_UNLISTED",
                    "error",
                    manifest.Path,
                    new OrphanCrateDiagnosticDetails(ManifestKind: manifest.Kind))
                : new OrphanCrateDiagnostic(
                    "ORPHAN_CRATE_EMPTY_BUILD",
                    "error",
                    manifest.Path,
                    new OrphanCrateDiagnosticDetails(
                        BuildPath: emptyBuild.Path,
                        ManifestKind: manifest.Kind)));
        }

        var orderedDiagnostics = diagnostics
            .OrderBy(diagnostic => diagnostic.Code, StringComparer.Ordinal)
            .ThenBy(diagnostic => diagnostic.Path, UnicodeScalarOrdinalComparer)
            .ThenBy(diagnostic => CanonicalDetails(diagnostic.Details), StringComparer.Ordinal)
            .ToArray();
        return new OrphanCrateValidationResult(orderedDiagnostics, pendingExemptionCount);
    }

    public static IReadOnlyList<TrackedArtifactDiagnostic> ValidateTrackedArtifactSnapshot(
        IReadOnlyList<TrackedArtifactEntry> entries)
    {
        return ValidateTrackedArtifactSnapshot(TrackedArtifactUnicodeVersion, entries);
    }

    public static IReadOnlyList<TrackedArtifactDiagnostic> ValidateTrackedArtifactSnapshot(
        string unicodeVersion,
        IReadOnlyList<TrackedArtifactEntry> entries)
    {
        if (!string.Equals(unicodeVersion, TrackedArtifactUnicodeVersion, StringComparison.Ordinal))
        {
            throw new ArgumentException(
                $"tracked artifact Unicode version must be {TrackedArtifactUnicodeVersion}",
                nameof(unicodeVersion));
        }
        var diagnostics = new List<TrackedArtifactDiagnostic>();
        foreach (var entry in entries)
        {
            var (normalizedPath, problem) = NormalizeTrackedArtifactPath(entry.Path);
            var details = new TrackedArtifactDiagnosticDetails(
                entry.Ordinal,
                entry.EntryKind,
                problem);

            if (problem is not null)
            {
                diagnostics.Add(new TrackedArtifactDiagnostic(
                    "TRACKED_ARTIFACT_PATH_INVALID",
                    "error",
                    RedactedTrackedArtifactPath,
                    details));
                continue;
            }

            if (normalizedPath is not null && normalizedPath
                    .Split('/')
                    .Any(IsForbiddenTrackedArtifactComponent))
            {
                diagnostics.Add(new TrackedArtifactDiagnostic(
                    "TRACKED_ARTIFACT_FORBIDDEN",
                    "error",
                    normalizedPath,
                    details));
            }
        }

        return diagnostics
            .OrderBy(diagnostic => diagnostic.Code, StringComparer.Ordinal)
            .ThenBy(diagnostic => diagnostic.Path, UnicodeScalarOrdinalComparer)
            .ThenBy(diagnostic => CanonicalDetails(diagnostic.Details), StringComparer.Ordinal)
            .ToArray();
    }

    public static string? ValidateCiFullBuildToolchains(string repoRoot, IReadOnlyList<PackageSpec> packages)
    {
        var ciPath = Path.Combine(repoRoot, ".github", "workflows", "ci.yml");
        if (!File.Exists(ciPath))
        {
            return null;
        }

        var workflow = File.ReadAllText(ciPath);
        if (!workflow.Contains("Full build on main merge", StringComparison.Ordinal))
        {
            return null;
        }

        var compactWorkflow = Regex.Replace(workflow, @"\s+", string.Empty);
        var missingOutputBinding = new List<string>();
        var missingMainForce = new List<string>();

        var languages = packages
            .Select(package => BuildToolApp.ToolchainForLanguage(package.Language))
            .Where(language => CiManagedToolchainLanguages.Contains(language))
            .Distinct(StringComparer.Ordinal)
            .OrderBy(language => language, StringComparer.Ordinal);

        foreach (var language in languages)
        {
            var outputBinding = $"needs_{language}:${{{{steps.toolchains.outputs.needs_{language}}}}}";
            if (!compactWorkflow.Contains(outputBinding, StringComparison.Ordinal))
            {
                missingOutputBinding.Add(language);
            }

            if (!compactWorkflow.Contains($"needs_{language}=true", StringComparison.Ordinal))
            {
                missingMainForce.Add(language);
            }
        }

        if (missingOutputBinding.Count == 0 && missingMainForce.Count == 0)
        {
            return null;
        }

        var parts = new List<string>();
        if (missingOutputBinding.Count > 0)
        {
            parts.Add($"detect outputs for forced main full builds are not normalized through steps.toolchains for: {string.Join(", ", missingOutputBinding)}");
        }

        if (missingMainForce.Count > 0)
        {
            parts.Add($"forced main full-build path does not explicitly enable toolchains for: {string.Join(", ", missingMainForce)}");
        }

        return $"{ciPath.Replace('\\', '/')}: {string.Join("; ", parts)}";
    }

    private static (string? Path, string? Problem) NormalizeTrackedArtifactPath(string path)
    {
        var normalized = path.Replace('\\', '/');
        if (normalized.Length == 0)
        {
            return (null, "EMPTY");
        }

        if (normalized.EnumerateRunes().Count() > 512)
        {
            return (null, "TOO_LONG");
        }

        if (!string.Equals(normalized, TrackedArtifactUnicode17.Nfc(normalized), StringComparison.Ordinal))
        {
            return (null, "NON_NFC");
        }

        if (normalized.StartsWith('/'))
        {
            return (null, "ABSOLUTE");
        }

        if (normalized.Length >= 2 &&
            char.IsAsciiLetter(normalized[0]) &&
            normalized[1] == ':')
        {
            return (null, "DRIVE_QUALIFIED");
        }

        if (normalized.Split('/').Any(segment => segment.Length == 0))
        {
            return (null, "EMPTY_SEGMENT");
        }

        if (normalized.Any(character => character < 32 || "<>:\"|?*".Contains(character)))
        {
            return (null, "UNSAFE_CHARACTER");
        }

        foreach (var segment in normalized.Split('/'))
        {
            if (segment is "." or "..")
            {
                return (null, "DOT_SEGMENT");
            }

            if (segment.EndsWith(' ') || segment.EndsWith('.'))
            {
                return (null, "TRAILING_DOT_OR_SPACE");
            }

            var basename = FullUppercaseForReservedBasename(segment.Split('.', 2)[0]);
            if (WindowsReservedBasenames.Contains(basename))
            {
                return (null, "RESERVED_BASENAME");
            }
        }

        return (normalized, null);
    }

    private static OrphanBuildFile? FindCoveringBuild(
        IReadOnlyList<OrphanBuildFile> buildFiles,
        string manifestPath,
        string state)
    {
        return buildFiles
            .Where(buildFile => string.Equals(buildFile.State, state, StringComparison.Ordinal))
            .Select(buildFile => new
            {
                BuildFile = buildFile,
                Parent = PortableParentPath(buildFile.Path),
                Name = PortableBaseName(buildFile.Path),
            })
            .Where(candidate =>
                IsUnderOrphanScanRoot(candidate.Parent) &&
                (string.Equals(manifestPath, candidate.Parent, StringComparison.Ordinal) ||
                 manifestPath.StartsWith($"{candidate.Parent}/", StringComparison.Ordinal)))
            .OrderByDescending(candidate => candidate.Parent.Count(character => character == '/') + 1)
            .ThenBy(candidate => OrphanBuildNameRank[candidate.Name])
            .ThenBy(candidate => candidate.BuildFile.Path, UnicodeScalarOrdinalComparer)
            .Select(candidate => candidate.BuildFile)
            .FirstOrDefault();
    }

    private static bool IsPortableOrphanPath(string path)
    {
        if (path.Length == 0 || path.EnumerateRunes().Count() > 512)
        {
            return false;
        }
        if (!string.Equals(path, TrackedArtifactUnicode17.Nfc(path), StringComparison.Ordinal))
        {
            return false;
        }
        if (path.StartsWith('/') || path.Contains('\\') || path.Contains("//", StringComparison.Ordinal))
        {
            return false;
        }
        if (path.Length >= 2 && char.IsAsciiLetter(path[0]) && path[1] == ':')
        {
            return false;
        }
        if (path.Any(character => character < 32 || "<>:\"|?*".Contains(character)))
        {
            return false;
        }

        foreach (var segment in path.Split('/'))
        {
            if (segment is "" or "." or ".." || segment.EndsWith(' ') || segment.EndsWith('.'))
            {
                return false;
            }
            var basename = TrackedArtifactUnicode17.FullUppercase(segment.Split('.', 2)[0]);
            if (WindowsReservedBasenames.Contains(basename))
            {
                return false;
            }
        }
        return true;
    }

    private static bool IsBlankOrphanReason(string reason)
    {
        // Python str.strip(), used by the independent fixture oracle, follows
        // the Unicode whitespace property plus the four information separators
        // U+001C..U+001F. .NET's Rune.IsWhiteSpace omits those separators, so
        // include them explicitly instead of inheriting a cross-runtime drift
        // that could let a reasonless exemption suppress a real orphan.
        return reason.Length == 0 || reason.EnumerateRunes().All(rune =>
            Rune.IsWhiteSpace(rune) || rune.Value is >= 0x1c and <= 0x1f);
    }

    private static string OrphanPathIdentity(string path)
    {
        return TrackedArtifactUnicode17.CaseFold(TrackedArtifactUnicode17.Nfc(path));
    }

    private static bool IsUnderOrphanScanRoot(string path)
    {
        return string.Equals(path, OrphanScanRoot, StringComparison.Ordinal) ||
               path.StartsWith($"{OrphanScanRoot}/", StringComparison.Ordinal);
    }

    private static bool IsOrphanArtifactPath(string path)
    {
        return path.Split('/').Any(OrphanSkipComponents.Contains);
    }

    private static string PortableParentPath(string path)
    {
        var separator = path.LastIndexOf('/');
        return separator < 0 ? string.Empty : path[..separator];
    }

    private static string PortableBaseName(string path)
    {
        var separator = path.LastIndexOf('/');
        return separator < 0 ? path : path[(separator + 1)..];
    }

    private static bool IsForbiddenTrackedArtifactComponent(string component)
    {
        // NFKC resolves compatibility characters such as full-width letters,
        // mathematical script letters, and ligatures before invariant folding.
        // Sharp-s is the remaining full case-fold expansion that can produce
        // ASCII-only output after NFKC, so handle it explicitly.
        var identity = TrackedArtifactUnicode17.NfkcCaseFold(component);
        return string.Equals(identity, ForbiddenTrackedArtifactComponent, StringComparison.Ordinal);
    }

    private static string FullUppercaseForReservedBasename(string value)
    {
        // The closed reserved-name set is ASCII. U+0131 DOTLESS I is the only
        // full-uppercase-to-ASCII mapping that can participate in one of those
        // names and differs from .NET's invariant single-scalar casing.
        return TrackedArtifactUnicode17.FullUppercase(value);
    }

    private static int CompareUnicodeScalars(string left, string right)
    {
        var leftIndex = 0;
        var rightIndex = 0;
        while (leftIndex < left.Length && rightIndex < right.Length)
        {
            var leftRune = Rune.GetRuneAt(left, leftIndex);
            var rightRune = Rune.GetRuneAt(right, rightIndex);
            var comparison = leftRune.Value.CompareTo(rightRune.Value);
            if (comparison != 0)
            {
                return comparison;
            }

            leftIndex += leftRune.Utf16SequenceLength;
            rightIndex += rightRune.Utf16SequenceLength;
        }

        return (left.Length - leftIndex).CompareTo(right.Length - rightIndex);
    }

    private static string CanonicalDetails(TrackedArtifactDiagnosticDetails details)
    {
        var canonical = new SortedDictionary<string, object>(StringComparer.Ordinal)
        {
            ["entry_kind"] = details.EntryKind,
            ["ordinal"] = details.Ordinal,
        };
        if (details.Problem is not null)
        {
            canonical["problem"] = details.Problem;
        }

        return JsonSerializer.Serialize(canonical);
    }

    private static string CanonicalDetails(OrphanCrateDiagnosticDetails details)
    {
        var canonical = new SortedDictionary<string, object>(StringComparer.Ordinal);
        if (details.BuildPath is not null)
        {
            canonical["build_path"] = details.BuildPath;
        }
        if (details.EntryPath is not null)
        {
            canonical["entry_path"] = details.EntryPath;
        }
        if (details.Kind is not null)
        {
            canonical["kind"] = details.Kind;
        }
        if (details.Line is not null)
        {
            canonical["line"] = details.Line.Value;
        }
        if (details.ManifestKind is not null)
        {
            canonical["manifest_kind"] = details.ManifestKind;
        }
        if (details.Problem is not null)
        {
            canonical["problem"] = details.Problem;
        }
        return JsonSerializer.Serialize(canonical);
    }
}

public sealed class ProcessResult
{
    public required string Stdout { get; init; }
    public required string Stderr { get; init; }
    public required int ReturnCode { get; init; }
}

public static class ProcessRunner
{
    public static ProcessResult RunShellCommand(string command, string workingDirectory)
    {
        if (OperatingSystem.IsWindows())
        {
            return RunProcess("cmd", $"/c {command}", workingDirectory, useShell: false);
        }

        return RunProcess("/bin/sh", $"-lc \"{command.Replace("\"", "\\\"", StringComparison.Ordinal)}\"", workingDirectory, useShell: false);
    }

    public static ProcessResult RunProcess(string fileName, string arguments, string workingDirectory, bool useShell)
    {
        return Run(new ProcessStartInfo
        {
            FileName = fileName,
            Arguments = arguments,
            WorkingDirectory = workingDirectory,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = useShell,
            CreateNoWindow = true,
        });
    }

    // Run a program with each argument passed through exactly as given, and
    // read its standard output as UTF-8. The platform default would be the
    // console code page on Windows, which garbles non-ASCII file names.
    public static ProcessResult RunProcess(string fileName, IReadOnlyList<string> arguments, string workingDirectory)
    {
        var startInfo = new ProcessStartInfo
        {
            FileName = fileName,
            WorkingDirectory = workingDirectory,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false),
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        foreach (var argument in arguments)
        {
            startInfo.ArgumentList.Add(argument);
        }

        return Run(startInfo);
    }

    private static ProcessResult Run(ProcessStartInfo startInfo)
    {
        using var process = new Process { StartInfo = startInfo };

        process.Start();
        var stdout = process.StandardOutput.ReadToEnd();
        var stderr = process.StandardError.ReadToEnd();
        process.WaitForExit();

        return new ProcessResult
        {
            Stdout = stdout,
            Stderr = stderr,
            ReturnCode = process.ExitCode,
        };
    }
}

public sealed class ExecuteBuildsOptions
{
    public required IReadOnlyList<PackageSpec> Packages { get; init; }
    public required DirectedGraph Graph { get; init; }
    public required BuildCache Cache { get; init; }
    public required IReadOnlyDictionary<string, string> PackageHashes { get; init; }
    public required IReadOnlyDictionary<string, string> DependencyHashes { get; init; }
    public bool Force { get; init; }
    public bool DryRun { get; init; }
    public int? MaxJobs { get; init; }
    public HashSet<string>? AffectedSet { get; init; }
}

public static class Executor
{
    public static async Task<Dictionary<string, BuildResult>> ExecuteBuildsAsync(ExecuteBuildsOptions options)
    {
        var packagesByName = options.Packages.ToDictionary(package => package.Name, StringComparer.Ordinal);
        var results = new Dictionary<string, BuildResult>(StringComparer.Ordinal);
        var groups = options.Graph.IndependentGroups();
        var maxJobs = Math.Max(1, options.MaxJobs ?? Environment.ProcessorCount);

        foreach (var group in groups)
        {
            var ready = new List<PackageSpec>();
            foreach (var packageName in group)
            {
                if (!packagesByName.TryGetValue(packageName, out var package))
                {
                    continue;
                }

                var dependencyFailed = options.Graph
                    .Predecessors(packageName)
                    .Where(results.ContainsKey)
                    .Select(name => results[name])
                    .Any(result => result.Status is "failed" or "dep-skipped");
                if (dependencyFailed)
                {
                    results[packageName] = new BuildResult(packageName, "dep-skipped", 0, string.Empty, string.Empty, 0);
                    continue;
                }

                var needsBuild = options.Force
                    || options.AffectedSet is not null && options.AffectedSet.Contains(packageName)
                    || options.AffectedSet is null &&
                       options.Cache.NeedsBuild(packageName, options.PackageHashes[packageName], options.DependencyHashes[packageName]);

                if (!needsBuild)
                {
                    results[packageName] = new BuildResult(packageName, "skipped", 0, string.Empty, string.Empty, 0);
                    continue;
                }

                if (options.DryRun)
                {
                    results[packageName] = new BuildResult(packageName, "would-build", 0, string.Empty, string.Empty, 0);
                    continue;
                }

                ready.Add(package);
            }

            using var semaphore = new SemaphoreSlim(maxJobs);
            var tasks = ready.Select(async package =>
            {
                await semaphore.WaitAsync().ConfigureAwait(false);
                try
                {
                    return await RunPackageBuildAsync(package).ConfigureAwait(false);
                }
                finally
                {
                    semaphore.Release();
                }
            }).ToArray();

            foreach (var result in await Task.WhenAll(tasks).ConfigureAwait(false))
            {
                results[result.PackageName] = result;
                options.Cache.Record(
                    result.PackageName,
                    options.PackageHashes[result.PackageName],
                    options.DependencyHashes[result.PackageName],
                    result.Status == "built" ? "success" : "failed");
            }
        }

        return results;
    }

    private static async Task<BuildResult> RunPackageBuildAsync(PackageSpec package)
    {
        var stopwatch = Stopwatch.StartNew();
        var stdout = new StringBuilder();
        var stderr = new StringBuilder();

        foreach (var command in package.BuildCommands)
        {
            var result = await Task.Run(() => ProcessRunner.RunShellCommand(command, package.Path)).ConfigureAwait(false);
            stdout.Append(result.Stdout);
            stderr.Append(result.Stderr);
            if (result.ReturnCode != 0)
            {
                stopwatch.Stop();
                return new BuildResult(
                    package.Name,
                    "failed",
                    stopwatch.Elapsed.TotalSeconds,
                    stdout.ToString(),
                    stderr.ToString(),
                    result.ReturnCode);
            }
        }

        stopwatch.Stop();
        return new BuildResult(package.Name, "built", stopwatch.Elapsed.TotalSeconds, stdout.ToString(), stderr.ToString(), 0);
    }
}

public static class BuildToolApp
{
    public static readonly string[] AllToolchains = ToolchainDetection.CanonicalToolchains.ToArray();

    public static string ToolchainForLanguage(string language) =>
        language == "starlark" ? "go" : ToolchainDetection.ToolchainForLanguage(language);

    public static async Task<int> RunAsync(string[] args)
    {
        CliOptions options;
        try
        {
            options = Cli.Parse(args);
        }
        catch (ArgumentException exception)
        {
            Console.Error.WriteLine($"Error: {exception.Message}");
            Console.Error.WriteLine(Cli.HelpText());
            return 1;
        }

        if (options.Help)
        {
            Console.WriteLine(Cli.HelpText());
            return 0;
        }

        var repoRoot = options.Root is not null
            ? Path.GetFullPath(options.Root)
            : FindRepoRoot();
        if (repoRoot is null)
        {
            Console.Error.WriteLine("Error: Could not find repo root (.git directory).");
            Console.Error.WriteLine("Use --root to specify the repo root.");
            return 1;
        }

        var codeRoot = Path.Combine(repoRoot, "code");
        if (!Directory.Exists(codeRoot))
        {
            Console.Error.WriteLine($"Error: {codeRoot} does not exist.");
            return 1;
        }

        var packages = Discovery.DiscoverPackages(codeRoot);
        if (packages.Count == 0)
        {
            Console.Error.WriteLine("No packages found.");
            return 0;
        }

        if (!string.Equals(options.Language, "all", StringComparison.Ordinal))
        {
            packages = packages
                .Where(package => package.Language == options.Language)
                .ToArray();
            if (packages.Count == 0)
            {
                Console.Error.WriteLine($"No {options.Language} packages found.");
                return 0;
            }
        }

        if (options.ValidateBuildFiles)
        {
            var validationError = Validator.ValidateBuildContracts(repoRoot, packages);
            if (validationError is not null)
            {
                Console.Error.WriteLine("BUILD/CI validation failed:");
                Console.Error.WriteLine($"  - {validationError}");
                Console.Error.WriteLine("Fix the BUILD file or CI workflow so isolated and full-build runs stay correct.");
                return 1;
            }
        }

        Console.WriteLine($"Discovered {packages.Count} packages");

        DirectedGraph graph;
        try
        {
            graph = Resolver.ResolveDependencies(packages);
        }
        catch (DependencySelfEdgeException error)
        {
            // Malformed input: the stable, root-free diagnostic and exit 2.
            Console.Error.WriteLine(error.Message);
            return 2;
        }

        HashSet<string>? affectedSet = null;
        var ciToolchains = new HashSet<string>(StringComparer.Ordinal);
        var force = options.Force;

        if (!force)
        {
            var changedFiles = GitDiff.GetChangedFiles(repoRoot, options.DiffBase);
            if (changedFiles.Count > 0)
            {
                if (changedFiles.Contains(CiWorkflow.WorkflowPath, StringComparer.Ordinal))
                {
                    var ciChange = CiWorkflow.AnalyzeChanges(repoRoot, options.DiffBase);
                    if (ciChange.RequiresFullRebuild)
                    {
                        Console.WriteLine("Git diff: ci.yml changed in shared ways -- rebuilding everything");
                        force = true;
                    }
                    else
                    {
                        ciToolchains = ciChange.Toolchains;
                        if (ciToolchains.Count > 0)
                        {
                            Console.WriteLine($"Git diff: ci.yml changed only toolchain-scoped setup for {string.Join(", ", CiWorkflow.SortedToolchains(ciToolchains))}");
                        }
                    }
                }

                if (!force)
                {
                    var changedPackages = GitDiff.MapFilesToPackages(changedFiles, packages, repoRoot);
                    affectedSet = changedPackages.Count > 0
                        ? graph.AffectedNodes(changedPackages)
                        : [];
                    Console.WriteLine(changedPackages.Count > 0
                        ? $"Git diff: {changedPackages.Count} packages changed, {affectedSet.Count} affected (including dependents)"
                        : "Git diff: no package files changed -- nothing to build");
                }
            }
            else
            {
                Console.WriteLine("Git diff unavailable -- falling back to hash-based cache");
            }
        }

        var toolchainPackages = packages
            .Select(package => package.Language == "starlark" ? package with { Language = "go" } : package)
            .ToArray();
        var toolchainDetection = ToolchainDetection.EvaluateProductionPackages(
            toolchainPackages,
            affectedSet,
            force || affectedSet is null,
            ciToolchains);
        if (toolchainDetection.Outcome == "error")
        {
            foreach (var diagnostic in toolchainDetection.Diagnostics)
            {
                var package = diagnostic.Package is null ? string.Empty : $" package={diagnostic.Package}";
                Console.Error.WriteLine($"{diagnostic.Code}: severity={diagnostic.Severity}{package}");
            }

            return 1;
        }

        var languagesNeeded = new Dictionary<string, bool>(toolchainDetection.Toolchains, StringComparer.Ordinal);
        languagesNeeded["go"] = true;

        if (options.EmitPlan)
        {
            var planPath = Path.IsPathRooted(options.PlanFile)
                ? options.PlanFile
                : Path.Combine(repoRoot, options.PlanFile);
            var plan = new BuildPlan
            {
                SchemaVersion = PlanFile.CurrentSchemaVersion,
                DiffBase = options.DiffBase,
                Force = force,
                AffectedPackages = affectedSet?.OrderBy(name => name, StringComparer.Ordinal).ToList(),
                Packages = packages
                    .Select(package => new BuildPlanPackageEntry
                    {
                        Name = package.Name,
                        RelativePath = Path.GetRelativePath(repoRoot, package.Path).Replace('\\', '/'),
                        Language = package.Language,
                        BuildCommands = package.BuildCommands.ToList(),
                    })
                    .ToList(),
                DependencyEdges = graph.Edges().Select(edge => new List<string> { edge.From, edge.To }).ToList(),
                LanguagesNeeded = languagesNeeded,
            };

            PlanFile.Write(plan, planPath);
            Console.WriteLine($"Build plan written to {planPath}");
            if (options.DetectLanguages)
            {
                OutputLanguageFlags(languagesNeeded);
            }

            return 0;
        }

        if (options.DetectLanguages)
        {
            OutputLanguageFlags(languagesNeeded);
            return 0;
        }

        Dictionary<string, string> packageHashes;
        try
        {
            var trackedBefore = Hasher.CaptureTrackedBoundarySnapshot(repoRoot, packages);
            packageHashes = packages.ToDictionary(
                package => package.Name,
                package => Hasher.HashPackage(package, repoRoot, trackedBefore),
                StringComparer.Ordinal);
            var trackedAfter = Hasher.CaptureTrackedBoundarySnapshot(repoRoot, packages);
            if (!Hasher.TrackedSnapshotsEqual(trackedBefore, trackedAfter))
            {
                throw new SourceHashException("SOURCE_HASH_TRACKED_SNAPSHOT_UNSTABLE");
            }
        }
        catch (SourceHashException error)
        {
            Console.Error.WriteLine(error.Message);
            return 1;
        }
        var dependencyHashes = packages.ToDictionary(
            package => package.Name,
            package => Hasher.HashDependencies(package.Name, graph, packageHashes),
            StringComparer.Ordinal);

        var cachePath = Path.IsPathRooted(options.CacheFile)
            ? options.CacheFile
            : Path.Combine(repoRoot, options.CacheFile);
        var cache = new BuildCache();
        cache.Load(cachePath);

        var results = await Executor.ExecuteBuildsAsync(new ExecuteBuildsOptions
        {
            Packages = packages,
            Graph = graph,
            Cache = cache,
            PackageHashes = packageHashes,
            DependencyHashes = dependencyHashes,
            Force = force,
            DryRun = options.DryRun,
            MaxJobs = options.Jobs,
            AffectedSet = affectedSet,
        }).ConfigureAwait(false);

        if (!options.DryRun)
        {
            cache.Save(cachePath);
        }

        Reporter.PrintReport(results);
        return results.Values.Any(result => result.Status == "failed") ? 1 : 0;
    }

    public static string? FindRepoRoot(string? start = null)
    {
        var current = Path.GetFullPath(start ?? Environment.CurrentDirectory);
        while (true)
        {
            if (Directory.Exists(Path.Combine(current, ".git")))
            {
                return current;
            }

            var parent = Directory.GetParent(current);
            if (parent is null)
            {
                return null;
            }

            current = parent.FullName;
        }
    }

    private static void OutputLanguageFlags(IReadOnlyDictionary<string, bool> languagesNeeded)
    {
        var githubOutput = Environment.GetEnvironmentVariable("GITHUB_OUTPUT");
        foreach (var toolchain in AllToolchains)
        {
            var line = $"needs_{toolchain}={(languagesNeeded.TryGetValue(toolchain, out var needed) && needed ? "true" : "false")}";
            Console.WriteLine(line);
            if (!string.IsNullOrWhiteSpace(githubOutput))
            {
                File.AppendAllText(githubOutput, line + Environment.NewLine);
            }
        }
    }
}
