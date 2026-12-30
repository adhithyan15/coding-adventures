import AppKit
import Foundation
import SwiftUI

private struct Story: Decodable {
    enum Variant: String, Decodable {
        case primary, secondary, success, danger, warning, info, light, dark
    }
    enum Size: String, Decodable {
        case sm, md, lg
    }

    let label: String?
    let variant: Variant?
    let size: Size?
    let disabled: Bool?
}

private enum RenderFailure: Error {
    case oversizedRequest
    case missingImage
}

@main
struct ButtonPreview {
    @MainActor
    static func main() {
        do {
            try render()
        } catch {
            FileHandle.standardError.write(Data("SwiftUI Button preview failed.\n".utf8))
            exit(EXIT_FAILURE)
        }
    }

    @MainActor
    private static func render() throws {
        let limit = 8 * 1024
        let input = FileHandle.standardInput.readData(ofLength: limit + 1)
        guard input.count <= limit else { throw RenderFailure.oversizedRequest }
        let story = try JSONDecoder().decode(Story.self, from: input)
        let button = ButtonView(
            label: story.label ?? "",
            variant: story.variant?.rawValue ?? "primary",
            size: story.size?.rawValue ?? "md",
            disabled: story.disabled ?? false,
            dispatch: { _ in }
        )
        let renderer = ImageRenderer(
            content: button.padding(16).frame(width: 400, height: 300, alignment: .topLeading)
        )
        guard let image = renderer.cgImage,
              let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        else { throw RenderFailure.missingImage }
        try FileHandle.standardOutput.write(contentsOf: png)
    }
}
