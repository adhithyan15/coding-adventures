import BuildToolCore
import Foundation
import Testing

struct DiscoveryTests {
    // ADJ rulebook packages are named by their whole path below packages/adj.
    @Test
    func adjPackagesAreNamedByWholePath() {
        for name in ["facts/physics", "formulas/physics", "facts/python"] {
            let path = "/repo/code/packages/adj/\(name)"
            #expect(Discovery.inferLanguage(path: path) == "adj")
            #expect(Discovery.inferPackageName(path: path, language: "adj") == "adj/\(name)")
        }
    }

    @Test
    func inferLanguageIncludesSwift() {
        #expect(Discovery.inferLanguage(path: "/repo/code/packages/swift/trig") == "swift")
        #expect(Discovery.inferLanguage(path: "/repo/code/packages/custom/go") == "unknown")
        #expect(
            Discovery.inferPackageName(
                path: "/repo/code/programs/elixir/grammar_tools",
                language: "elixir"
            ) == "elixir/programs/grammar_tools"
        )
    }

    @Test
    func discoverPackagesFindsSwiftPackage() throws {
        let root = try makeTempDirectory(label: "discovery")
        defer { try? FileManager.default.removeItem(atPath: root) }

        try writeFile(
            (root as NSString).appendingPathComponent("packages/swift/trig/BUILD"),
            "swift test\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent("packages/python/logic-gates/BUILD"),
            "pytest\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent("packages/swift/trig/Sources/Trig/main.swift"),
            "print(\"hi\")\n"
        )

        let packages = try Discovery.discoverPackages(root: root)
        #expect(packages.map(\.name) == ["python/logic-gates", "swift/trig"])
        #expect(packages.last?.language == "swift")
        #expect(packages.last?.buildCommands == ["swift test"])
    }

    @Test
    func discoveryExcludesOnlyExactDistNewstyleDirectory() throws {
        let root = try makeTempDirectory(label: "discovery_dist_newstyle")
        defer { try? FileManager.default.removeItem(atPath: root) }

        try writeFile(
            (root as NSString).appendingPathComponent(
                "code/packages/haskell/exact-parent/dist-newstyle/BUILD"
            ),
            "cabal test\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent(
                "code/packages/haskell/near-parent/dist-newstyle-example/BUILD"
            ),
            "cabal test\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent(
                "code/packages/haskell/case-parent/Dist-Newstyle/BUILD"
            ),
            "cabal test\n"
        )

        let packages = try Discovery.discoverPackages(
            root: (root as NSString).appendingPathComponent("code")
        )

        #expect(Discovery.skipDirectories.contains("dist-newstyle"))
        #expect(
            packages.map(\.name) == [
                "haskell/Dist-Newstyle",
                "haskell/dist-newstyle-example",
            ]
        )
    }

    @Test
    func sourceHashingReusesExactDistNewstyleExclusion() throws {
        let root = try makeTempDirectory(label: "hash_dist_newstyle")
        defer { try? FileManager.default.removeItem(atPath: root) }

        try writeFile((root as NSString).appendingPathComponent("root.swift"), "let root = 1\n")
        try writeFile(
            (root as NSString).appendingPathComponent("exact/dist-newstyle/generated.swift"),
            "let generated = 1\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent(
                "near/dist-newstyle-example/preserved.swift"
            ),
            "let nearName = 1\n"
        )
        let package = BuildPackage(name: "swift/example", path: root, language: "swift")
        let normalizedRoot = root.replacingOccurrences(of: "\\", with: "/") + "/"
        let files = try Hasher.collectSourceFiles(package).map {
            $0.replacingOccurrences(of: "\\", with: "/")
                .replacingOccurrences(of: normalizedRoot, with: "")
        }

        #expect(
            files == [
                "near/dist-newstyle-example/preserved.swift",
                "root.swift",
            ]
        )
    }

    @Test
    func discoveryExcludesOnlyExactDuneBuildDirectory() throws {
        let root = try makeTempDirectory(label: "discovery_dune_build")
        defer { try? FileManager.default.removeItem(atPath: root) }

        try writeFile(
            (root as NSString).appendingPathComponent(
                "code/packages/ocaml/exact-parent/_build/BUILD"
            ),
            "dune build\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent(
                "code/packages/ocaml/near-parent/_build-example/BUILD"
            ),
            "dune build\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent(
                "code/packages/ocaml/case-parent/_Build/BUILD"
            ),
            "dune build\n"
        )

        let packages = try Discovery.discoverPackages(
            root: (root as NSString).appendingPathComponent("code")
        )

        #expect(Discovery.skipDirectories.contains("_build"))
        #expect(
            packages.map(\.name) == [
                "ocaml/_Build",
                "ocaml/_build-example",
            ]
        )
    }

    @Test
    func sourceHashingReusesExactDuneBuildExclusion() throws {
        let root = try makeTempDirectory(label: "hash_dune_build")
        defer { try? FileManager.default.removeItem(atPath: root) }

        try writeFile((root as NSString).appendingPathComponent("root.swift"), "let root = 1\n")
        try writeFile(
            (root as NSString).appendingPathComponent("exact/_build/generated.swift"),
            "let generated = 1\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent("near/_build-example/preserved.swift"),
            "let nearName = 1\n"
        )
        try writeFile(
            (root as NSString).appendingPathComponent("case/_Build/preserved.swift"),
            "let caseVariant = 1\n"
        )
        let package = BuildPackage(name: "swift/example", path: root, language: "swift")
        let normalizedRoot = root.replacingOccurrences(of: "\\", with: "/") + "/"
        let files = try Hasher.collectSourceFiles(package).map {
            $0.replacingOccurrences(of: "\\", with: "/")
                .replacingOccurrences(of: normalizedRoot, with: "")
        }

        #expect(
            files == [
                "case/_Build/preserved.swift",
                "near/_build-example/preserved.swift",
                "root.swift",
            ]
        )
    }

    #if os(Windows)
    @Test(.disabled("directory symbolic links require host capability on Windows"))
    #else
    @Test
    #endif
    func sourceHashingDoesNotFollowDirectorySymbolicLinks() throws {
        let root = try makeTempDirectory(label: "hash_directory_link_root")
        let outside = try makeTempDirectory(label: "hash_directory_link_outside")
        defer {
            try? FileManager.default.removeItem(atPath: root)
            try? FileManager.default.removeItem(atPath: outside)
        }

        try writeFile((root as NSString).appendingPathComponent("root.swift"), "let root = 1\n")
        try writeFile(
            (outside as NSString).appendingPathComponent("external.swift"),
            "let external = 1\n"
        )
        try FileManager.default.createSymbolicLink(
            atPath: (root as NSString).appendingPathComponent("linked"),
            withDestinationPath: outside
        )

        let package = BuildPackage(name: "swift/example", path: root, language: "swift")
        let normalizedRoot = root.replacingOccurrences(of: "\\", with: "/") + "/"
        let files = try Hasher.collectSourceFiles(package).map {
            $0.replacingOccurrences(of: "\\", with: "/")
                .replacingOccurrences(of: normalizedRoot, with: "")
        }

        #expect(files == ["root.swift"])
    }

    #if os(Windows)
    @Test
    func sourceHashingDoesNotFollowWindowsDirectoryJunctions() throws {
        let root = try makeTempDirectory(label: "hash_junction_root")
        let outside = try makeTempDirectory(label: "hash_junction_outside")
        let junction = (root as NSString).appendingPathComponent("linked")
        defer {
            try? FileManager.default.removeItem(atPath: junction)
            try? FileManager.default.removeItem(atPath: root)
            try? FileManager.default.removeItem(atPath: outside)
        }

        try writeFile((root as NSString).appendingPathComponent("root.swift"), "let root = 1\n")
        try writeFile(
            (outside as NSString).appendingPathComponent("external.swift"),
            "let external = 1\n"
        )

        let process = Process()
        process.executableURL = URL(
            fileURLWithPath: ProcessInfo.processInfo.environment["ComSpec"]
                ?? "C:\\Windows\\System32\\cmd.exe"
        )
        let commandJunction = junction.replacingOccurrences(of: "/", with: "\\")
        let commandOutside = outside.replacingOccurrences(of: "/", with: "\\")
        process.arguments = [
            "/d",
            "/c",
            "mklink",
            "/J",
            commandJunction,
            commandOutside,
        ]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = output
        try process.run()
        process.waitUntilExit()
        let commandOutput = String(
            decoding: output.fileHandleForReading.readDataToEndOfFile(),
            as: UTF8.self
        )
        #expect(process.terminationStatus == 0, "junction creation failed: \(commandOutput)")
        guard process.terminationStatus == 0 else {
            return
        }

        let package = BuildPackage(name: "swift/example", path: root, language: "swift")
        let normalizedRoot = root.replacingOccurrences(of: "\\", with: "/") + "/"
        let files = try Hasher.collectSourceFiles(package).map {
            $0.replacingOccurrences(of: "\\", with: "/")
                .replacingOccurrences(of: normalizedRoot, with: "")
        }

        #expect(files == ["root.swift"])
    }
    #endif

    @Test
    func languageRegistryConsumesSharedFixture() throws {
        let fixture = try loadSharedDiscoveryFixture("discovery-language-registry.json")
        let root = try materializeSharedDiscoveryFixture(fixture, label: "discovery_registry")
        defer { try? FileManager.default.removeItem(atPath: root) }

        let packages = try Discovery.discoverPackages(
            root: (root as NSString).appendingPathComponent("code")
        )
        let actual = packages.map { package in
            [
                package.name,
                package.language,
                package.path
                    .replacingOccurrences(of: "\\", with: "/")
                    .replacingOccurrences(
                        of: root.replacingOccurrences(of: "\\", with: "/") + "/",
                        with: ""
                    ),
            ]
        }
        let expected = try #require(fixture.expected.result.packages).map {
            [$0.name, $0.language, $0.relPath]
        }

        #expect(actual == expected)
    }

    @Test
    func duplicateIdentityConsumesSharedFixture() throws {
        let fixture = try loadSharedDiscoveryFixture("discovery-duplicate-identity.json")
        let root = try materializeSharedDiscoveryFixture(fixture, label: "discovery_duplicate")
        defer { try? FileManager.default.removeItem(atPath: root) }

        do {
            _ = try Discovery.discoverPackages(
                root: (root as NSString).appendingPathComponent("code")
            )
            Issue.record("duplicate qualified identities must fail closed")
        } catch let error as DuplicatePackageIdentityError {
            let diagnostic = try #require(fixture.expected.diagnostics.first)
            #expect(error.code == diagnostic.code)
            #expect(error.package == diagnostic.package)
            #expect(error.paths == diagnostic.details.paths)
            #expect(error.paths.first == diagnostic.path)
            let expected =
                "\(diagnostic.code): package=\(diagnostic.package) paths=\(diagnostic.details.paths.joined(separator: ","))"
            #expect(error.localizedDescription == expected)
            #expect(!error.localizedDescription.contains(root))
        }
    }

    @Test
    func realCLIFailsClosedOnSharedDuplicateIdentityFixture() throws {
        let fixture = try loadSharedDiscoveryFixture("discovery-duplicate-identity.json")
        let root = try materializeSharedDiscoveryFixture(fixture, label: "discovery_duplicate_cli")
        defer { try? FileManager.default.removeItem(atPath: root) }

        let process = Process()
        let stdout = Pipe()
        let stderr = Pipe()
        process.executableURL = try buildToolExecutableURL()
        process.arguments = ["--root", root, "--force", "--dry-run"]
        process.standardOutput = stdout
        process.standardError = stderr
        try process.run()
        process.waitUntilExit()

        let diagnostic = try #require(fixture.expected.diagnostics.first)
        let expected =
            "\(diagnostic.code): package=\(diagnostic.package) paths=\(diagnostic.details.paths.joined(separator: ","))\n"
        let actualStderr = String(
            decoding: stderr.fileHandleForReading.readDataToEndOfFile(),
            as: UTF8.self
        )

        #expect(process.terminationStatus == 2)
        #expect(actualStderr == expected)
        #expect(!actualStderr.contains(root))
        #expect(stdout.fileHandleForReading.readDataToEndOfFile().isEmpty)
    }
}
