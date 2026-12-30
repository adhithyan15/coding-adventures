import Foundation
import SwiftUI

private struct Stories: Decodable {
    struct Story: Decodable {
        struct Fixtures: Decodable {
            let label: String
            let variant: String
            let size: String
            let disabled: Bool?
        }

        let name: String
        let fixtures: Fixtures
    }

    let stories: [Story]
}

private enum ProbeError: Error, Equatable {
    case missingPlatformButton
    case expectation(String)
}

private func inspect(_ view: some View) throws -> RecordedButton {
    guard let button = AnyView(view).recordedButton else {
        throw ProbeError.missingPlatformButton
    }
    return button
}

private func require(_ condition: Bool, _ evidence: String) throws {
    guard condition else { throw ProbeError.expectation(evidence) }
}

@main
struct CheckButton {
    static func main() throws {
        let sizeExpectations: [String: (font: CGFloat, padding: CGFloat)] = [
            "sm": (13, 6), "md": (14, 8), "lg": (18, 12),
        ]
        let catalogue = URL(fileURLWithPath: CommandLine.arguments[1])
        let stories = try JSONDecoder().decode(Stories.self, from: Data(contentsOf: catalogue))
        var exercised = Set<String>()
        for story in stories.stories {
            let fixture = story.fixtures
            guard let size = sizeExpectations[fixture.size] else {
                throw ProbeError.expectation("Unsupported size in \(story.name)")
            }
            let disabled = fixture.disabled ?? false
            var actions: [String] = []
            let view = ButtonView(label: fixture.label, variant: fixture.variant, size: fixture.size,
                                  disabled: disabled) { actions.append($0.mosaicName) }
            let button = try inspect(view.body)
            try require(button.role == "button", "\(story.name) must use the platform Button")
            try require(button.label == fixture.label, "\(story.name) lost the platform label")
            try require(button.identifier == "button", "\(story.name) lost the accessibility identifier")
            try require(button.enabled == !disabled, "\(story.name) lowered the wrong disabled state")
            try require(button.fontSize == size.font && button.padding == size.padding,
                        "\(story.name) lowered the wrong font size or padding")
            try require(button.opacity == (disabled ? 0.4 : 1), "\(story.name) lowered the wrong opacity")
            try require(button.activate() == !disabled, "\(story.name) was not activated as expected")
            try require(actions == (disabled ? [] : ["onClick"]), "\(story.name) dispatched the wrong actions")
            exercised.insert(story.name)
        }
        try require(Set(["Primary", "Disabled", "Size sm", "Size md", "Size lg"]).isSubset(of: exercised),
                    "The catalogue must exercise activation, disabled state and all three sizes")
        do {
            _ = try inspect(Text(verbatim: "Platform Button failed to mount"))
            throw ProbeError.expectation("A missing platform control must fail inspection")
        } catch ProbeError.missingPlatformButton {
            // A view without the control is a typed conformance failure.
        }
        print("Checked \(exercised.count) generated SwiftUI Button stories and a missing-control fault")
    }
}
