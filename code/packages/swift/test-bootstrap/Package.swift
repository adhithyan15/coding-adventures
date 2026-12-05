// swift-tools-version: 5.9
// ============================================================================
// Package.swift -- TestBootstrap (TF01l / VER05k / VER06l)
// ============================================================================
//
// The Swift L0 bootstrap harness, Level 1 matchers, VER05k property-based
// testing engine, and VER06l fuzz engine. Zero external package dependencies:
// only the Swift standard library and Foundation.
//
// Part of the coding-adventures educational computing stack.
// ============================================================================

import PackageDescription

let package = Package(
    name: "TestBootstrap",
    // TaskLocal (the async half of the shrink-budget scope) needs the concurrency runtime.
    platforms: [.macOS(.v10_15), .iOS(.v13), .tvOS(.v13), .watchOS(.v6)],
    products: [
        .library(name: "TestBootstrap", targets: ["TestBootstrap"]),
        .executable(name: "self-corpus-runner", targets: ["self-corpus-runner"]),
    ],
    targets: [
        .target(
            name: "TestBootstrap"
        ),
        .executableTarget(
            name: "self-corpus-runner",
            dependencies: ["TestBootstrap"],
            path: "Sources/SelfCorpusRunner"
        ),
        .testTarget(
            name: "TestBootstrapTests",
            dependencies: ["TestBootstrap"]
        ),
    ]
)
