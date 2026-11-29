// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "historical-web",
    products: [.library(name: "HistoricalWeb", targets: ["HistoricalWeb"])],
    dependencies: [.package(path: "../test-bootstrap")],
    targets: [
        .target(name: "HistoricalWeb"),
        .testTarget(
            name: "HistoricalWebTests",
            dependencies: ["HistoricalWeb", .product(name: "TestBootstrap", package: "test-bootstrap")]
        ),
    ]
)
