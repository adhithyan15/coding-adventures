// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "MosaicBookNative",
    targets: [
        .target(name: "MosaicBookStories"),
        .testTarget(name: "MosaicBookStoriesTests", dependencies: ["MosaicBookStories"]),
    ]
)
