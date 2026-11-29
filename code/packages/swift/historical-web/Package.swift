// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "historical-web",
    products: [.library(name: "HistoricalWeb", targets: ["HistoricalWeb"])],
    targets: [.target(name: "HistoricalWeb")]
)
