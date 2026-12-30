import Foundation
import SwiftUI

@main
private enum EntryPoint {
    @MainActor
    static func main() {
        guard CommandLine.arguments.dropFirst().elementsEqual(["--verify-bundle"]) else {
            MosaicBookNative.main()
            return
        }

        do {
            let catalogue = try loadCatalogue(from: .main)
            guard catalogue.stories.contains(where: {
                $0.name == "Primary" && $0.fixtures.label == "Primary" && $0.fixtures.disabled != true
            }), catalogue.stories.contains(where: {
                $0.name == "Disabled" && $0.fixtures.label == "Disabled" && $0.fixtures.disabled == true
            }), catalogue.stories.contains(where: {
                $0.name == "Native Default" && $0.presentation == .native && $0.fixtures.label == "Save" && $0.fixtures.disabled == false
            }), catalogue.stories.contains(where: {
                $0.name == "Native Disabled" && $0.presentation == .native && $0.fixtures.label == "Save" && $0.fixtures.disabled == true
            }), catalogue.stories.contains(where: {
                $0.name == "Branded" && $0.presentation == .branded && $0.fixtures.label == "Save" && $0.fixtures.disabled != true
            }), catalogue.stories.contains(where: {
                $0.name == "Branded Disabled" && $0.presentation == .branded && $0.fixtures.label == "Save" && $0.fixtures.disabled == true
            }) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            print("Verified packaged native-default, branded, Primary, and Disabled Button stories.")
        } catch {
            FileHandle.standardError.write(Data("Bundle check failed. \(error.localizedDescription)\n".utf8))
            exit(EXIT_FAILURE)
        }
    }
}

private func loadCatalogue(from bundle: Bundle) throws -> ButtonStories {
    guard let file = bundle.url(forResource: "Button.stories", withExtension: "json") else {
        throw CocoaError(.fileNoSuchFile)
    }
    return try JSONDecoder().decode(ButtonStories.self, from: Data(contentsOf: file))
}

struct MosaicBookNative: App {
    private let catalogue = Result { try loadCatalogue(from: .main) }

    private var requestedStory: String? {
        let arguments = CommandLine.arguments
        return arguments.count == 3 && arguments[1] == "--story" ? arguments[2] : nil
    }

    var body: some Scene {
        WindowGroup("MosaicBook Native") {
            switch catalogue {
            case .success(let catalogue):
                ButtonStoryBrowser(stories: catalogue.stories, requestedStory: requestedStory)
            case .failure(let error):
                Text("Could not load Button stories. \(error.localizedDescription)")
                    .padding()
            }
        }
        .defaultSize(width: 720, height: 420)
    }
}

private struct ButtonStoryBrowser: View {
    let stories: [ButtonStories.Story]
    @State private var playback: StoryPlayback

    init(stories: [ButtonStories.Story], requestedStory: String?) {
        self.stories = stories
        _playback = State(initialValue: StoryPlayback(stories: stories, requestedStory: requestedStory))
    }

    var body: some View {
        NavigationSplitView {
            List(stories, selection: Binding(get: { playback.storyID }, set: { playback.select($0) })) { story in
                Text(story.name).tag(story.id)
            }
            .navigationTitle("Button Stories")
        } detail: {
            if let story = stories.first(where: { $0.id == playback.storyID }) {
                VStack(alignment: .leading, spacing: 20) {
                    Text(story.name).font(.title2)
                    if story.presentation == .native {
                        NativeDefaultButtonView(
                            label: story.fixtures.label ?? "",
                            disabled: story.fixtures.disabled ?? false
                        ) { event in
                            playback.record(event.mosaicName)
                        }
                    } else {
                        ButtonView(
                            label: story.fixtures.label ?? "",
                            variant: story.fixtures.variant?.rawValue ?? "primary",
                            size: story.fixtures.size?.rawValue ?? "md",
                            disabled: story.fixtures.disabled ?? false
                        ) { event in
                            playback.record(event.mosaicName)
                        }
                    }
                    Text("Actions: \(playback.count)")
                        .accessibilityIdentifier("action-count")
                    if let event = playback.lastEvent {
                        Text("Last action: \(event)")
                            .accessibilityIdentifier("last-action")
                    }
                    Spacer()
                }
                .padding(24)
                .frame(maxWidth: .infinity, alignment: .leading)
                .navigationTitle("Toolkit Button")
            }
        }
    }
}
