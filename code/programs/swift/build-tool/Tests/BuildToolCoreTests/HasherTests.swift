@testable import BuildToolCore
import Foundation
import Testing
#if os(Windows)
import WinSDK
#endif

struct HasherTests {
    private struct SourceCollectionFixture: Decodable {
        struct Input: Decodable {
            struct Options: Decodable {
                struct Candidate: Decodable {
                    let path: String
                    let kind: String
                    let contentHex: String?

                    enum CodingKeys: String, CodingKey {
                        case path
                        case kind
                        case contentHex = "content_hex"
                    }
                }

                let mode: String
                let language: String
                let packageRoot: String
                let registrySHA256: String
                let declaredSrcs: [String]
                let candidates: [Candidate]

                enum CodingKeys: String, CodingKey {
                    case mode
                    case language
                    case packageRoot = "package_root"
                    case registrySHA256 = "registry_sha256"
                    case declaredSrcs = "declared_srcs"
                    case candidates
                }
            }

            let options: Options
        }

        struct Expected: Decodable {
            struct Result: Decodable {
                struct File: Decodable {
                    let path: String
                    let digest: String
                }

                let files: [File]
            }

            let result: Result
        }

        let input: Input
        let expected: Expected
    }

    private struct HashingFixture: Decodable {
        struct Workspace: Decodable {
            struct File: Decodable {
                let path: String
                let contentUTF8: String

                enum CodingKeys: String, CodingKey {
                    case path
                    case contentUTF8 = "content_utf8"
                }
            }

            let files: [File]
        }

        struct Input: Decodable {
            struct Options: Decodable {
                let package: String
                let includePaths: [String]

                enum CodingKeys: String, CodingKey {
                    case package
                    case includePaths = "include_paths"
                }
            }

            let options: Options
        }

        struct Expected: Decodable {
            struct Result: Decodable {
                let packageDigest: String

                enum CodingKeys: String, CodingKey {
                    case packageDigest = "package_digest"
                }
            }

            let result: Result
        }

        let workspace: Workspace
        let input: Input
        let expected: Expected
    }

    private struct RepositorySourceCollectionFixture: Decodable {
        struct Input: Decodable {
            struct Options: Decodable {
                struct Candidate: Decodable {
                    let path: String
                    let kind: String
                    let tracked: Bool
                    let contentHex: String?

                    enum CodingKeys: String, CodingKey {
                        case path
                        case kind
                        case tracked
                        case contentHex = "content_hex"
                    }
                }

                let language: String
                let packageRoot: String
                let boundarySHA256: String
                let candidates: [Candidate]

                enum CodingKeys: String, CodingKey {
                    case language
                    case packageRoot = "package_root"
                    case boundarySHA256 = "boundary_sha256"
                    case candidates
                }
            }

            let options: Options
        }

        struct Expected: Decodable {
            struct Result: Decodable {
                struct File: Decodable, Equatable {
                    let path: String
                    let digest: String
                }

                let files: [File]
            }

            let result: Result
        }

        let input: Input
        let expected: Expected
    }

    private func fixtureURL(_ name: String) -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("../../../specs/fixtures/build-tool-v1/cases")
            .appendingPathComponent(name)
            .standardizedFileURL
    }

    private func registryURL() -> URL {
        fixtureURL("unused")
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("language-source-input-registry.json")
            .standardizedFileURL
    }

    private func repositoryBoundaryURL() -> URL {
        fixtureURL("unused")
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("repository-source-input-boundary.json")
            .standardizedFileURL
    }

    private func decodeHex(_ value: String) throws -> Data {
        guard value.count.isMultiple(of: 2) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        var bytes: [UInt8] = []
        bytes.reserveCapacity(value.count / 2)
        var index = value.startIndex
        while index < value.endIndex {
            let end = value.index(index, offsetBy: 2)
            guard let byte = UInt8(value[index ..< end], radix: 16) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            bytes.append(byte)
            index = end
        }
        return Data(bytes)
    }

    private func relativePaths(_ paths: [String], root: String) -> [String] {
        let normalizedRoot = root.replacingOccurrences(of: "\\", with: "/") + "/"
        return paths.map {
            $0.replacingOccurrences(of: "\\", with: "/")
                .replacingOccurrences(of: normalizedRoot, with: "")
        }
    }

    @Test(arguments: [
        "source-collection-extension.json",
        "source-collection-declared.json",
        "source-collection-registry-roles.json",
        "source-collection-engram-wasm-exact-inputs.json",
        "source-collection-typescript-blog-exact-inputs.json",
        "source-collection-typescript-landing-page-exact-inputs.json",
        "source-collection-typescript-site-foreign-package.json",
    ])
    func consumesNeutralSourceCollectionFixture(_ name: String) throws {
        let fixture = try JSONDecoder().decode(
            SourceCollectionFixture.self,
            from: Data(contentsOf: fixtureURL(name))
        )
        #expect(
            fixture.input.options.registrySHA256
                == Hasher.languageSourceInputRegistryDigest
        )
        let root = try makeTempDirectory(label: "hasher_fixture")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            fixture.input.options.packageRoot
        )

        for candidate in fixture.input.options.candidates
            where candidate.kind == "file"
                && !candidate.path.hasPrefix("linked/")
                && !candidate.path.hasPrefix("reparse/") {
            try writeData(
                (packageRoot as NSString).appendingPathComponent(candidate.path),
                try decodeHex(candidate.contentHex ?? "")
            )
        }

        let declared = fixture.input.options.mode == "declared_sources"
        let package = BuildPackage(
            name: fixture.input.options.packageRoot,
            path: packageRoot,
            language: fixture.input.options.language,
            isStarlark: declared,
            declaredSrcs: fixture.input.options.declaredSrcs
        )
        let actual = relativePaths(
            try Hasher.collectSourceFiles(package, repositoryRoot: root),
            root: packageRoot
        )

        #expect(actual == fixture.expected.result.files.map(\.path))
    }

    @Test
    func productionRegistryExactlyEqualsCheckedNeutralRegistry() throws {
        let checkedData = try Data(contentsOf: registryURL())
        let checked = try JSONDecoder().decode(
            LanguageSourceInputRegistry.self,
            from: checkedData
        )
        let checkedObject = try #require(
            JSONSerialization.jsonObject(with: checkedData) as? NSDictionary
        )
        let productionObject = try #require(
            JSONSerialization.jsonObject(
                with: JSONEncoder().encode(Hasher.languageSourceInputRegistry)
            ) as? NSDictionary
        )
        let checkedText = try #require(String(data: checkedData, encoding: .utf8))
        let missingSelectorData = Data(
            checkedText.replacingOccurrences(
                of: "required_capabilities.json",
                with: "required_capabilities.missing"
            ).utf8
        )
        let missingSelector = try #require(
            JSONSerialization.jsonObject(with: missingSelectorData) as? NSDictionary
        )
        var extraFields = try #require(checkedObject as? [String: Any])
        extraFields["undeclared_selector_role"] = [".extra"]
        let extraSelector = extraFields as NSDictionary

        #expect(checkedObject.isEqual(productionObject))
        #expect(!missingSelector.isEqual(productionObject))
        #expect(!extraSelector.isEqual(productionObject))
        #expect(checked.languages.count == 23)
        #expect(Set(checked.languages.map(\.language)).count == 23)
        #expect(
            Hasher.languageSourceInputRegistryDigest
                == "dd4c5c02625d1ee106222b28fd1c3f44468804e927d153902f6d77e04453928b"
        )
        #expect(
            try Hasher.canonicalLanguageSourceInputRegistryDigest(from: checkedData)
                == Hasher.languageSourceInputRegistryDigest
        )
    }

    @Test
    func productionRepositoryBoundaryExactlyEqualsCheckedNeutralRegistry() throws {
        let checkedData = try Data(contentsOf: repositoryBoundaryURL())
        let checked = try JSONDecoder().decode(
            RepositorySourceInputBoundaryRegistry.self,
            from: checkedData
        )
        let checkedObject = try #require(
            JSONSerialization.jsonObject(with: checkedData) as? NSDictionary
        )
        let productionObject = try #require(
            JSONSerialization.jsonObject(
                with: JSONEncoder().encode(Hasher.repositorySourceInputBoundaryRegistry)
            ) as? NSDictionary
        )

        #expect(checkedObject.isEqual(productionObject))
        #expect(checked.boundaries.count == 48)
        #expect(checked.boundaries.flatMap(\.inputs).count == 64)
        #expect(Set(checked.boundaries.flatMap(\.inputs).map(\.path)).count == 55)
        #expect(
            Hasher.repositorySourceInputBoundaryDigest
                == "345eeed0d67dbda115fa1b42eb00d3b06c844f29deb1158ea9622aac1f135b64"
        )
        #expect(
            try Hasher.canonicalRepositorySourceInputBoundaryDigest(from: checkedData)
                == Hasher.repositorySourceInputBoundaryDigest
        )
        #expect(
            checked.languageSourceInputRegistrySHA256
                == Hasher.languageSourceInputRegistryDigest
        )
    }

    @Test(arguments: [
        "source-collection-repository-cross-language-workspace.json",
        "source-collection-repository-dart-hash-map.json",
        "source-collection-repository-direct-build-inputs.json",
        "source-collection-repository-link-boundaries.json",
        "source-collection-repository-python-workspace.json",
        "source-collection-repository-rust-boundary.json",
        "source-collection-repository-rust-game-clock-exact-inputs.json",
        "source-collection-repository-rust-fixed-point-exact-inputs.json",
        "source-collection-repository-swift-hash-map.json",
        "source-collection-repository-starlark-load.json",
        "source-collection-repository-typescript-program-shared.json",
        "source-collection-repository-typescript-shared.json",
        "source-collection-repository-typescript-game-input-frame-proof-inputs.json",
        "source-collection-repository-typescript-snapshot-catalog-inputs.json",
        "source-collection-repository-visicalc-deno-cross-package.json",
    ])
    func consumesNeutralRepositoryBoundaryFixture(_ name: String) throws {
        let fixture = try JSONDecoder().decode(
            RepositorySourceCollectionFixture.self,
            from: Data(contentsOf: fixtureURL(name))
        )
        let options = fixture.input.options
        let actual = try Hasher.selectRepositoryBoundaryCandidates(
            language: options.language,
            packageRoot: options.packageRoot,
            boundaryDigest: options.boundarySHA256,
            candidates: try options.candidates.map {
                RepositoryBoundaryCandidate(
                    path: $0.path,
                    kind: $0.kind,
                    tracked: $0.tracked,
                    content: try decodeHex($0.contentHex ?? "")
                )
            }
        )

        #expect(
            actual.map { RepositorySourceCollectionFixture.Expected.Result.File(
                path: $0.path,
                digest: $0.digest
            ) } == fixture.expected.result.files
        )
    }

    @Test
    func rustWorkspaceBoundaryHasExactlyNineSwiftConsumers() {
        let consumers = Set(
            Hasher.repositorySourceInputBoundaryRegistry.boundaries
                .filter { $0.inputs.contains { $0.path == "code/packages/rust/Cargo.toml" } }
                .flatMap(\.appliesTo.exactRoots)
                .filter { $0.hasPrefix("code/packages/swift/") || $0.hasPrefix("code/programs/swift/") }
        )

        #expect(consumers == Set([
            "code/packages/swift/Barcode1D",
            "code/packages/swift/IrcServerNative",
            "code/packages/swift/PaintCodecPNGNative",
            "code/packages/swift/PaintVmDirect2DNative",
            "code/packages/swift/PaintVmMetalNative",
            "code/packages/swift/conduit",
            "code/packages/swift/md5-native",
            "code/packages/swift/sha256-native",
            "code/programs/swift/conduit-hello",
        ]))
    }

    @Test
    func boundaryOnlyDiffSelectsEveryExactSwiftConsumer() throws {
        let root = "/repo"
        let roots = [
            "code/packages/swift/Barcode1D",
            "code/packages/swift/IrcServerNative",
            "code/packages/swift/PaintCodecPNGNative",
            "code/packages/swift/PaintVmDirect2DNative",
            "code/packages/swift/PaintVmMetalNative",
            "code/packages/swift/conduit",
            "code/packages/swift/md5-native",
            "code/packages/swift/sha256-native",
            "code/programs/swift/conduit-hello",
        ]
        let packages = roots.map { relativeRoot in
            BuildPackage(
                name: "swift/\((relativeRoot as NSString).lastPathComponent)",
                path: "\(root)/\(relativeRoot)",
                language: "swift"
            )
        }
        let packagePaths = Dictionary(
            uniqueKeysWithValues: packages.map { ($0.name, $0.path) }
        )

        let selected = try GitDiff.mapFilesToPackages(
            changedFiles: ["code/packages/rust/Cargo.toml"],
            packagePaths: packagePaths,
            repoRoot: root,
            packages: packages
        )
        #expect(selected == Set(packages.map(\.name)))

        let nearPath = try GitDiff.mapFilesToPackages(
            changedFiles: ["code/packages/rust/Cargo.toml.copy"],
            packagePaths: packagePaths,
            repoRoot: root,
            packages: packages
        )
        #expect(nearPath.isEmpty)
    }

    @Test
    func packageHashIncludesOnlyTrackedExactRepositoryBoundaryInputs() throws {
        let root = try makeTempDirectory(label: "hasher_repository_boundary")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/Barcode1D"
        )
        let cargoManifest = (root as NSString).appendingPathComponent(
            "code/packages/rust/Cargo.toml"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("Sources/Main.swift"),
            "let value = 1\n"
        )
        try writeFile(cargoManifest, "[workspace]\n")
        let package = BuildPackage(
            name: "swift/Barcode1D",
            path: packageRoot,
            language: "swift"
        )

        #expect(throws: (any Error).self) {
            _ = try Hasher.hashPackage(package, repositoryRoot: root)
        }

        let first = try Hasher.hashPackage(
            package,
            repositoryRoot: root,
            trackedRepositoryPaths: ["code/packages/rust/Cargo.toml"]
        )
        try writeFile(cargoManifest, "[workspace]\nmembers = []\n")
        let second = try Hasher.hashPackage(
            package,
            repositoryRoot: root,
            trackedRepositoryPaths: ["code/packages/rust/Cargo.toml"]
        )
        #expect(first != second)

        let untracked = try Hasher.hashPackage(
            package,
            repositoryRoot: root,
            trackedRepositoryPaths: []
        )
        try writeFile(cargoManifest, "[workspace]\nresolver = \"2\"\n")
        #expect(
            try Hasher.hashPackage(
                package,
                repositoryRoot: root,
                trackedRepositoryPaths: []
            ) == untracked
        )
    }

    @Test
    func trackedRepositoryEvidenceUsesOnlyStageZeroRegularFiles() throws {
        let root = try makeTempDirectory(label: "tracked_repository_evidence")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let manifest = "code/packages/rust/Cargo.toml"
        let config = "code/packages/rust/.cargo/config.toml"
        try runGitCommand(["init", "--quiet"], in: root)
        try writeFile((root as NSString).appendingPathComponent(manifest), "[workspace]\n")
        try writeFile((root as NSString).appendingPathComponent(config), "[build]\n")
        try runGitCommand(["add", "--", manifest], in: root)

        #expect(
            try GitDiff.getTrackedRegularFiles(
                repoRoot: root,
                exactPaths: [config, manifest]
            ) == [manifest]
        )

        try runGitCommand(["add", "--", config], in: root)
        #expect(
            try GitDiff.getTrackedRegularFiles(
                repoRoot: root,
                exactPaths: [config, manifest]
            ) == Set([config, manifest])
        )
    }

    @Test
    func canonicalJSONUnescapesSlashesWithoutDroppingLiteralBackslashes() {
        let escaped = Data(#"["a\/b","a\\\/b"]"#.utf8)
        let canonical = Hasher.jsonDataWithoutEscapedSlashes(escaped)

        #expect(String(decoding: canonical, as: UTF8.self) == #"["a/b","a\\/b"]"#)
    }

    @Test
    func swiftRegistryKeepsExactScopesInBothCollectionModes() throws {
        let root = try makeTempDirectory(label: "hasher_swift_registry")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/demo"
        )
        let candidates = [
            "BUILD",
            "required_capabilities.json",
            "nested/required_capabilities.json",
            "regen-embedded-grammars.sh",
            "nested/regen-embedded-grammars.sh",
            "Sources/Demo.swift",
            "Sources/Native/bridge.c",
            "Sources/Native/include/bridge.h",
            "Sources/Native/module.modulemap",
            "Other/bridge.h",
        ]
        for path in candidates {
            try writeFile(
                (packageRoot as NSString).appendingPathComponent(path),
                "input\n"
            )
        }

        let extensionPackage = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift"
        )
        #expect(
            relativePaths(
                try Hasher.collectSourceFiles(extensionPackage),
                root: packageRoot
            ) == [
                "BUILD",
                "Sources/Demo.swift",
                "Sources/Native/bridge.c",
                "Sources/Native/include/bridge.h",
                "Sources/Native/module.modulemap",
                "regen-embedded-grammars.sh",
                "required_capabilities.json",
            ]
        )

        let declaredPackage = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift",
            isStarlark: true,
            declaredSrcs: ["Sources/**/*.swift"]
        )
        #expect(
            relativePaths(
                try Hasher.collectSourceFiles(declaredPackage),
                root: packageRoot
            ) == [
                "BUILD",
                "Sources/Demo.swift",
                "regen-embedded-grammars.sh",
                "required_capabilities.json",
            ]
        )
    }

    @Test
    func unknownSourceLanguageFailsBeforeCollectingUniversalInputs() throws {
        let root = try makeTempDirectory(label: "hasher_unknown_registry")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/unknown/demo"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("BUILD"),
            "echo inert\n"
        )
        let package = BuildPackage(
            name: "unknown/demo",
            path: packageRoot,
            language: "unknown"
        )

        #expect(throws: (any Error).self) {
            _ = try Hasher.collectSourceFiles(package)
        }
    }

    @Test
    func packageExactInputsUseRepositoryPathInsteadOfPackageName() throws {
        let root = try makeTempDirectory(label: "hasher_package_exact_scope")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/rust/engram-wasm-copy"
        )
        for path in [
            "BUILD",
            "js/engram-mosaic-host-wasm.mjs",
            "js/smoke.mjs",
            "pkg/engram_engine.wasm",
        ] {
            try writeFile(
                (packageRoot as NSString).appendingPathComponent(path),
                "input\n"
            )
        }
        let package = BuildPackage(
            name: "rust/engram-wasm",
            path: packageRoot,
            language: "rust"
        )

        #expect(
            relativePaths(
                try Hasher.collectSourceFiles(package, repositoryRoot: root),
                root: packageRoot
            ) == ["BUILD"]
        )
    }

    @Test
    func registeredLegacySiteIdentityUsesTypeScriptInputs() throws {
        let root = try makeTempDirectory(label: "hasher_site_profile")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent("code/sites/blog")
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("BUILD"),
            "echo build\n"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent(
                "data/2026-05-08-capability-typed-stages.md"
            ),
            "# post\n"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("data/ignored.txt"),
            "ignored\n"
        )
        let package = BuildPackage(
            name: "unknown/blog",
            path: packageRoot,
            language: "unknown"
        )

        #expect(
            relativePaths(
                try Hasher.collectSourceFiles(package, repositoryRoot: root),
                root: packageRoot
            ) == [
                "BUILD",
                "data/2026-05-08-capability-typed-stages.md",
            ]
        )
        let initialHash = try Hasher.hashPackage(package, repositoryRoot: root)
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("data/ignored.txt"),
            "changed decoy\n"
        )
        #expect(try Hasher.hashPackage(package, repositoryRoot: root) == initialHash)
        try writeFile(
            (packageRoot as NSString).appendingPathComponent(
                "data/2026-05-08-capability-typed-stages.md"
            ),
            "# changed post\n"
        )
        #expect(try Hasher.hashPackage(package, repositoryRoot: root) != initialHash)
    }

    @Test
    func repositoryPackageRootMustMatchLanguageAndContainAName() throws {
        let root = try makeTempDirectory(label: "hasher_package_root_authority")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let mismatchedRoot = (root as NSString).appendingPathComponent(
            "code/packages/rust/demo"
        )
        try writeFile(
            (mismatchedRoot as NSString).appendingPathComponent("BUILD"),
            "echo inert\n"
        )
        let mismatched = BuildPackage(
            name: "swift/demo",
            path: mismatchedRoot,
            language: "swift"
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.collectSourceFiles(mismatched, repositoryRoot: root)
        }

        let laneRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift"
        )
        try FileManager.default.createDirectory(
            atPath: laneRoot,
            withIntermediateDirectories: true
        )
        let wholeLane = BuildPackage(
            name: "swift",
            path: laneRoot,
            language: "swift"
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.collectSourceFiles(wholeLane, repositoryRoot: root)
        }

        let unreviewedSiteRoot = (root as NSString).appendingPathComponent(
            "code/sites/unreviewed"
        )
        try writeFile(
            (unreviewedSiteRoot as NSString).appendingPathComponent("BUILD"),
            "echo inert\n"
        )
        let unreviewedSite = BuildPackage(
            name: "unknown/unreviewed",
            path: unreviewedSiteRoot,
            language: "unknown"
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.collectSourceFiles(unreviewedSite, repositoryRoot: root)
        }
    }

    @Test
    func candidateSelectionAndByteLimitsFailBeforeWidening() throws {
        let root = try makeTempDirectory(label: "hasher_input_limits")
        defer { try? FileManager.default.removeItem(atPath: root) }
        for name in ["c.swift", "a.swift", "b.swift"] {
            try writeFile((root as NSString).appendingPathComponent(name), "x\n")
        }

        #expect(throws: (any Error).self) {
            _ = try Hasher.boundedDirectoryEntries(root, maximumEntries: 2)
        }
        #expect(
            try Hasher.boundedDirectoryEntries(root, maximumEntries: 3)
                == ["a.swift", "b.swift", "c.swift"]
        )

        var selected: [String] = []
        try Hasher.appendSelectedInput("a.swift", to: &selected, maximumInputs: 1)
        #expect(throws: (any Error).self) {
            try Hasher.appendSelectedInput(
                "b.swift",
                to: &selected,
                maximumInputs: 1
            )
        }
        #expect(
            try Hasher.checkedPackageByteTotal(
                current: 6,
                fileBytes: 4,
                maximumFile: 4,
                maximumPackage: 10
            ) == 10
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.checkedPackageByteTotal(
                current: 0,
                fileBytes: 5,
                maximumFile: 4,
                maximumPackage: 10
            )
        }
        #expect(throws: (any Error).self) {
            _ = try Hasher.checkedPackageByteTotal(
                current: 7,
                fileBytes: 4,
                maximumFile: 4,
                maximumPackage: 10
            )
        }
        #expect(throws: (any Error).self) {
            _ = try Hasher.checkedPackageByteTotal(
                current: UInt64.max,
                fileBytes: 1,
                maximumFile: 1,
                maximumPackage: UInt64.max
            )
        }
    }

    #if !os(Windows)
    @Test
    func posixSnapshotRejectsConcurrentGrowthBeforeAppendingExtraBytes() throws {
        let root = try makeTempDirectory(label: "hasher_posix_growth")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let path = (root as NSString).appendingPathComponent(
            "code/packages/swift/demo/Sources/Demo.swift"
        )
        try writeData(path, Data([0x61]))

        #expect(throws: (any Error).self) {
            _ = try Hasher.readSecurePOSIXFileForGrowthTest(
                path,
                repositoryRoot: root
            ) {
                let writer = try #require(FileHandle(forWritingAtPath: path))
                try writer.seekToEnd()
                try writer.write(contentsOf: Data([0x62]))
                try writer.close()
            }
        }
    }
    #endif

    @Test
    func portablePathsRejectUnsafeUnicodeWindowsNamesAndFoldCollisions() throws {
        try Hasher.validatePortablePath("Sources/safe.swift")
        for path in [
            "Sources/e\u{0301}.swift",
            "Sources/CON.swift",
            "Sources/bad:name.swift",
            "Sources/trailing. ",
            "Sources/hidden\u{202E}.swift",
        ] {
            #expect(throws: (any Error).self) {
                try Hasher.validatePortablePath(path)
            }
        }

        var identities: [String: String] = [:]
        try Hasher.registerPortableIdentity(
            "Sources/straße.swift",
            in: &identities
        )
        #expect(throws: (any Error).self) {
            try Hasher.registerPortableIdentity(
                "Sources/strasse.swift",
                in: &identities
            )
        }
    }

    @Test
    func matchesNeutralHashingV1PackageDigest() throws {
        let fixture = try JSONDecoder().decode(
            HashingFixture.self,
            from: Data(contentsOf: fixtureURL("hashing-cache-missing.json"))
        )
        let root = try makeTempDirectory(label: "hasher_oracle")
        defer { try? FileManager.default.removeItem(atPath: root) }

        for file in fixture.workspace.files {
            try writeData(
                (root as NSString).appendingPathComponent(file.path),
                Data(file.contentUTF8.utf8)
            )
        }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/python/demo"
        )
        let declared = fixture.input.options.includePaths.map { path in
            String(path.dropFirst("code/packages/python/demo/".count))
        }
        let package = BuildPackage(
            name: fixture.input.options.package,
            path: packageRoot,
            language: "python",
            isStarlark: true,
            declaredSrcs: declared
        )

        #expect(
            try Hasher.hashPackage(package, repositoryRoot: root)
                == fixture.expected.result.packageDigest
        )
    }

    @Test
    func declaredSourceGlobWorkIsBoundedAcrossCandidates() throws {
        let root = try makeTempDirectory(label: "hasher_declared_glob_work")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/demo"
        )
        for index in 0 ..< 100 {
            try writeFile(
                (packageRoot as NSString).appendingPathComponent(
                    String(format: "src/file%03d.cs", index)
                ),
                "a"
            )
        }
        let patterns = (0 ..< 256).map { index in
            "unmatched/\(String(repeating: "a", count: 220))\(String(format: "%03d", index))*.cs"
        }
        let package = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift",
            isStarlark: true,
            declaredSrcs: patterns
        )

        #expect(throws: (any Error).self) {
            _ = try Hasher.collectSourceFiles(package, repositoryRoot: root)
        }

        let ambiguousClass = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift",
            isStarlark: true,
            declaredSrcs: ["src/[a--!].cs"]
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.collectSourceFiles(ambiguousClass, repositoryRoot: root)
        }

        let negatedClass = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift",
            isStarlark: true,
            declaredSrcs: ["src/[!a]*.cs"]
        )
        #expect(
            try Hasher.collectSourceFiles(negatedClass, repositoryRoot: root).count == 100
        )

        let descendingClass = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift",
            isStarlark: true,
            declaredSrcs: ["src/[z-a].cs"]
        )
        #expect(throws: (any Error).self) {
            _ = try GitDiff.mapFilesToPackages(
                changedFiles: ["code/packages/swift/demo/src/file000.cs"],
                packagePaths: ["swift/demo": packageRoot],
                repoRoot: root,
                packages: [descendingClass]
            )
        }
    }

    @Test
    func hashesEmptyPackagesAsSHA256OfEmptyBytes() throws {
        let root = try makeTempDirectory(label: "hasher_empty")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/empty"
        )
        try FileManager.default.createDirectory(
            atPath: packageRoot,
            withIntermediateDirectories: true
        )
        let package = BuildPackage(
            name: "swift/empty",
            path: packageRoot,
            language: "swift"
        )

        #expect(
            try Hasher.hashPackage(package, repositoryRoot: root)
                == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        )
    }

    @Test
    func pathFramingMakesSameContentRenamesObservable() throws {
        let root = try makeTempDirectory(label: "hasher_rename")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/rename"
        )
        let before = (packageRoot as NSString).appendingPathComponent("Sources/a.swift")
        let after = (packageRoot as NSString).appendingPathComponent("Sources/b.swift")
        try writeFile(before, "let answer = 42\n")
        let package = BuildPackage(
            name: "swift/rename",
            path: packageRoot,
            language: "swift"
        )
        let first = try Hasher.hashPackage(package, repositoryRoot: root)
        try FileManager.default.moveItem(atPath: before, toPath: after)

        #expect(try Hasher.hashPackage(package, repositoryRoot: root) != first)
    }

    @Test
    func hashesRawBytesAndUsesDeterministicUnicodePathOrdering() throws {
        let root = try makeTempDirectory(label: "hasher_bytes")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/bytes"
        )
        try writeData(
            (packageRoot as NSString).appendingPathComponent("Sources/β.swift"),
            Data([0x00, 0x0D, 0x0A, 0xFF])
        )
        try writeData(
            (packageRoot as NSString).appendingPathComponent("Sources/z.swift"),
            Data("same\r\n".utf8)
        )
        let package = BuildPackage(
            name: "swift/bytes",
            path: packageRoot,
            language: "swift"
        )
        let first = try Hasher.hashPackage(package, repositoryRoot: root)

        #expect(first.count == 64)
        #expect(try Hasher.hashPackage(package, repositoryRoot: root) == first)
        try writeData(
            (packageRoot as NSString).appendingPathComponent("Sources/β.swift"),
            Data([0x00, 0x0A, 0xFF])
        )
        #expect(try Hasher.hashPackage(package, repositoryRoot: root) != first)
    }

    @Test
    func declaredModeRetainsRootOCamlMetadata() throws {
        let root = try makeTempDirectory(label: "hasher_ocaml_metadata")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/ocaml/demo"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("demo.opam"),
            "opam-version: \"2.0\"\n"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("dune-project"),
            "(lang dune 3.0)\n"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("src/main.ml"),
            "let answer = 42\n"
        )
        let package = BuildPackage(
            name: "ocaml/demo",
            path: packageRoot,
            language: "ocaml",
            isStarlark: true,
            declaredSrcs: ["src/**/*.ml"]
        )

        #expect(
            relativePaths(try Hasher.collectSourceFiles(package), root: packageRoot)
                == ["demo.opam", "dune-project", "src/main.ml"]
        )
    }

    @Test
    func extensionModeCoversEveryEstablishedLanguageLane() throws {
        let root = try makeTempDirectory(label: "hasher_lane_registry")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let cases: [(String, [String])] = [
            ("csharp", ["Demo.csproj", "Program.cs", "global.json"]),
            ("dart", ["lib/demo.dart", "pubspec.yaml"]),
            ("elixir", ["lib/demo.ex", "mix.exs"]),
            ("fsharp", ["Demo.fsproj", "Program.fs", "global.json"]),
            ("go", ["go.mod", "main.go"]),
            ("haskell", ["Demo.cabal", "Main.hs", "cabal.project"]),
            ("java", ["build.gradle.kts", "src/Main.java"]),
            ("kotlin", ["settings.gradle.kts", "src/Main.kt"]),
            ("lua", ["demo.rockspec", "main.lua"]),
            ("perl", ["cpanfile", "lib/Demo.pm"]),
            ("python", ["demo.py", "pyproject.toml"]),
            ("ruby", ["demo.gemspec", "lib/demo.rb"]),
            ("rust", ["Cargo.toml", "src/lib.rs"]),
            ("swift", ["Package.swift", "Sources/Demo.swift"]),
            ("typescript", ["package.json", "src/demo.ts"]),
            ("ocaml", ["demo.opam", "dune-project", "src/demo.ml"]),
        ]

        for (language, expected) in cases {
            let packageRoot = (root as NSString).appendingPathComponent(
                "code/packages/\(language)/demo"
            )
            for path in expected {
                try writeFile(
                    (packageRoot as NSString).appendingPathComponent(path),
                    "source\n"
                )
            }
            try writeFile(
                (packageRoot as NSString).appendingPathComponent("ignored.txt"),
                "not a build input\n"
            )
            let package = BuildPackage(
                name: "\(language)/demo",
                path: packageRoot,
                language: language
            )
            #expect(
                relativePaths(try Hasher.collectSourceFiles(package), root: packageRoot)
                    == expected.sorted { $0.utf8.lexicographicallyPrecedes($1.utf8) },
                "missing portable inputs for \(language)"
            )
        }
    }

    @Test
    func declaredModeRetainsVariableRootManifestsOnly() throws {
        let root = try makeTempDirectory(label: "hasher_declared_manifests")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let cases: [(String, String)] = [
            ("ruby", "demo.gemspec"),
            ("lua", "demo.rockspec"),
            ("haskell", "demo.cabal"),
            ("ocaml", "demo.opam"),
            ("csharp", "Demo.csproj"),
            ("fsharp", "Demo.fsproj"),
            ("dotnet", "Demo.csproj"),
        ]

        for (language, manifest) in cases {
            let packageRoot = (root as NSString).appendingPathComponent(
                "code/packages/\(language)/demo"
            )
            try writeFile(
                (packageRoot as NSString).appendingPathComponent(manifest),
                "manifest\n"
            )
            try writeFile(
                (packageRoot as NSString).appendingPathComponent("nested/\(manifest)"),
                "nested manifest\n"
            )
            let package = BuildPackage(
                name: "\(language)/demo",
                path: packageRoot,
                language: language,
                isStarlark: true,
                declaredSrcs: ["src/**/*.never"]
            )
            #expect(
                relativePaths(try Hasher.collectSourceFiles(package), root: packageRoot)
                    == [manifest],
                "declared mode mishandled the root \(language) manifest"
            )
        }
    }

    @Test
    func emptyStarlarkSrcsFallsBackToExtensionCollection() throws {
        let root = try makeTempDirectory(label: "hasher_empty_declared_srcs")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/demo"
        )
        try writeFile(
            (packageRoot as NSString).appendingPathComponent("Sources/Demo.swift"),
            "let answer = 42\n"
        )
        let package = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift",
            isStarlark: true,
            declaredSrcs: []
        )

        #expect(
            relativePaths(try Hasher.collectSourceFiles(package), root: packageRoot)
                == ["Sources/Demo.swift"]
        )
    }

    @Test
    func missingPackageRootFailsClosedWithoutLeakingItsPath() throws {
        let root = try makeTempDirectory(label: "hasher_missing")
        defer { try? FileManager.default.removeItem(atPath: root) }
        let missing = (root as NSString).appendingPathComponent(
            "code/packages/swift/missing"
        )
        let package = BuildPackage(
            name: "swift/missing\n::error::forged",
            path: missing,
            language: "swift"
        )

        do {
            _ = try Hasher.hashPackage(package, repositoryRoot: root)
            Issue.record("missing package root was hashed as an empty package")
        } catch {
            #expect(error.localizedDescription.hasPrefix("HASH_PACKAGE_FAILED: package="))
            #expect(!error.localizedDescription.contains(root))
            #expect(!error.localizedDescription.contains("\n::error::"))
        }
    }

    @Test
    func freshCLIReportsCheckedRedactedHashFailure() throws {
        let root = try makeTempDirectory(label: "hasher_cli_failure")
        defer { try? FileManager.default.removeItem(atPath: root) }
        try FileManager.default.createDirectory(
            atPath: (root as NSString).appendingPathComponent(".git"),
            withIntermediateDirectories: false
        )
        let planPath = (root as NSString).appendingPathComponent("plan.json")
        let hostileName = "swift/missing\n\u{0085}\u{2028}\u{202E}::error::forged"
        try PlanIO.writePlan(
            BuildPlan(
                schemaVersion: PlanIO.currentSchemaVersion,
                diffBase: "origin/main",
                force: true,
                affectedPackages: nil,
                packages: [
                    PackageEntry(
                        name: hostileName,
                        relPath: "code/packages/swift/missing",
                        language: "swift",
                        buildCommands: ["swift test"]
                    ),
                ],
                dependencyEdges: [],
                languagesNeeded: ["swift": true]
            ),
            to: planPath
        )

        let process = Process()
        process.executableURL = try buildToolExecutableURL()
        process.arguments = [
            "--root", root,
            "--plan-file", "plan.json",
            "--dry-run",
        ]
        let standardOutput = Pipe()
        let standardError = Pipe()
        process.standardOutput = standardOutput
        process.standardError = standardError
        try process.run()
        process.waitUntilExit()
        let stdout = String(
            decoding: standardOutput.fileHandleForReading.readDataToEndOfFile(),
            as: UTF8.self
        ).replacingOccurrences(of: "\r\n", with: "\n")
        let stderr = String(
            decoding: standardError.fileHandleForReading.readDataToEndOfFile(),
            as: UTF8.self
        ).replacingOccurrences(of: "\r\n", with: "\n")

        #expect(process.terminationStatus == 2)
        #expect(stdout == "Loaded plan: 1 packages\n")
        #expect(
            stderr
                == "HASH_PACKAGE_FAILED: package=\"swift/missing\\n\\u0085\\u2028\\u202e::error::forged\"\n"
        )
        #expect(!stderr.contains(root))
        #expect(!stderr.contains("\u{0085}"))
        #expect(!stderr.contains("\u{2028}"))
        #expect(!stderr.contains("\u{202E}"))
    }

    @Test
    func freshCLIRejectsPackageBelowAncestorLink() throws {
        let root = try makeTempDirectory(label: "hasher_ancestor_link")
        let outside = try makeTempDirectory(label: "hasher_ancestor_outside")
        let link = (root as NSString).appendingPathComponent("code/packages/linked")
        defer {
            try? FileManager.default.removeItem(atPath: link)
            try? FileManager.default.removeItem(atPath: root)
            try? FileManager.default.removeItem(atPath: outside)
        }
        try FileManager.default.createDirectory(
            atPath: (root as NSString).appendingPathComponent(".git"),
            withIntermediateDirectories: false
        )
        try writeFile(
            (outside as NSString).appendingPathComponent("demo/Main.swift"),
            "let outside = true\n"
        )
        try FileManager.default.createDirectory(
            atPath: (link as NSString).deletingLastPathComponent,
            withIntermediateDirectories: true
        )

        #if os(Windows)
        let linkProcess = Process()
        linkProcess.executableURL = URL(
            fileURLWithPath: ProcessInfo.processInfo.environment["ComSpec"]
                ?? "C:\\Windows\\System32\\cmd.exe"
        )
        linkProcess.arguments = [
            "/d", "/c", "mklink", "/J",
            link.replacingOccurrences(of: "/", with: "\\"),
            outside.replacingOccurrences(of: "/", with: "\\"),
        ]
        let linkOutput = Pipe()
        linkProcess.standardOutput = linkOutput
        linkProcess.standardError = linkOutput
        try linkProcess.run()
        linkProcess.waitUntilExit()
        #expect(linkProcess.terminationStatus == 0)
        guard linkProcess.terminationStatus == 0 else { return }
        #else
        try FileManager.default.createSymbolicLink(
            atPath: link,
            withDestinationPath: outside
        )
        #endif

        let planPath = (root as NSString).appendingPathComponent("plan.json")
        try PlanIO.writePlan(
            BuildPlan(
                schemaVersion: PlanIO.currentSchemaVersion,
                diffBase: "origin/main",
                force: true,
                affectedPackages: nil,
                packages: [
                    PackageEntry(
                        name: "swift/linked-demo",
                        relPath: "code/packages/linked/demo",
                        language: "swift",
                        buildCommands: ["swift test"]
                    ),
                ],
                dependencyEdges: [],
                languagesNeeded: ["swift": true]
            ),
            to: planPath
        )

        let process = Process()
        process.executableURL = try buildToolExecutableURL()
        process.arguments = [
            "--root", root,
            "--plan-file", "plan.json",
            "--dry-run",
        ]
        let standardOutput = Pipe()
        let standardError = Pipe()
        process.standardOutput = standardOutput
        process.standardError = standardError
        try process.run()
        process.waitUntilExit()
        let stdout = String(
            decoding: standardOutput.fileHandleForReading.readDataToEndOfFile(),
            as: UTF8.self
        ).replacingOccurrences(of: "\r\n", with: "\n")
        let stderr = String(
            decoding: standardError.fileHandleForReading.readDataToEndOfFile(),
            as: UTF8.self
        ).replacingOccurrences(of: "\r\n", with: "\n")

        #expect(process.terminationStatus == 2)
        #expect(stdout == "Loaded plan: 1 packages\n")
        #expect(stderr == "HASH_PACKAGE_FAILED: package=\"swift/linked-demo\"\n")
        #expect(!stderr.contains(outside))
    }

    @Test
    func rejectsSourceHardlinkedToOutsideRepository() throws {
        let root = try makeTempDirectory(label: "hasher_hardlink_repo")
        let outside = try makeTempDirectory(label: "hasher_hardlink_outside")
        defer {
            try? FileManager.default.removeItem(atPath: root)
            try? FileManager.default.removeItem(atPath: outside)
        }
        let outsideFile = (outside as NSString).appendingPathComponent("outside.swift")
        let packageRoot = (root as NSString).appendingPathComponent(
            "code/packages/swift/demo"
        )
        let linkedFile = (packageRoot as NSString).appendingPathComponent(
            "Sources/Outside.swift"
        )
        try writeFile(outsideFile, "let outside = true\n")
        try FileManager.default.createDirectory(
            atPath: (linkedFile as NSString).deletingLastPathComponent,
            withIntermediateDirectories: true
        )
        #if os(Windows)
        let linked = linkedFile.withCString(encodedAs: UTF16.self) { destination in
            outsideFile.withCString(encodedAs: UTF16.self) { existing in
                CreateHardLinkW(destination, existing, nil)
            }
        }
        #expect(linked)
        guard linked else { return }
        #else
        try FileManager.default.linkItem(atPath: outsideFile, toPath: linkedFile)
        #endif
        let package = BuildPackage(
            name: "swift/demo",
            path: packageRoot,
            language: "swift"
        )

        #expect(throws: (any Error).self) {
            _ = try Hasher.hashPackage(package, repositoryRoot: root)
        }
    }

    #if os(Windows)
    @Test
    func rejectsPackageRootWindowsJunction() throws {
        let root = try makeTempDirectory(label: "hasher_root_junction")
        let outside = try makeTempDirectory(label: "hasher_root_outside")
        let junction = (root as NSString).appendingPathComponent(
            "code/packages/swift/linked"
        )
        defer {
            try? FileManager.default.removeItem(atPath: junction)
            try? FileManager.default.removeItem(atPath: root)
            try? FileManager.default.removeItem(atPath: outside)
        }
        try writeFile(
            (outside as NSString).appendingPathComponent("external.swift"),
            "let external = true\n"
        )
        try FileManager.default.createDirectory(
            atPath: (junction as NSString).deletingLastPathComponent,
            withIntermediateDirectories: true
        )
        let process = Process()
        process.executableURL = URL(
            fileURLWithPath: ProcessInfo.processInfo.environment["ComSpec"]
                ?? "C:\\Windows\\System32\\cmd.exe"
        )
        process.arguments = [
            "/d", "/c", "mklink", "/J",
            junction.replacingOccurrences(of: "/", with: "\\"),
            outside.replacingOccurrences(of: "/", with: "\\"),
        ]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = output
        try process.run()
        process.waitUntilExit()
        #expect(process.terminationStatus == 0)
        guard process.terminationStatus == 0 else { return }

        let package = BuildPackage(
            name: "swift/linked",
            path: junction,
            language: "swift"
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.hashPackage(package, repositoryRoot: root)
        }
    }
    #else
    @Test
    func rejectsPackageRootSymbolicLink() throws {
        let root = try makeTempDirectory(label: "hasher_root_link")
        let outside = try makeTempDirectory(label: "hasher_root_outside")
        let link = (root as NSString).appendingPathComponent(
            "code/packages/swift/linked"
        )
        defer {
            try? FileManager.default.removeItem(atPath: root)
            try? FileManager.default.removeItem(atPath: outside)
        }
        try writeFile(
            (outside as NSString).appendingPathComponent("external.swift"),
            "let external = true\n"
        )
        try FileManager.default.createDirectory(
            atPath: (link as NSString).deletingLastPathComponent,
            withIntermediateDirectories: true
        )
        try FileManager.default.createSymbolicLink(
            atPath: link,
            withDestinationPath: outside
        )

        let package = BuildPackage(
            name: "swift/linked",
            path: link,
            language: "swift"
        )
        #expect(throws: (any Error).self) {
            _ = try Hasher.hashPackage(package, repositoryRoot: root)
        }
    }
    #endif
}
