import Foundation

struct ButtonStories: Decodable {
    struct Story: Decodable, Identifiable {
        enum Presentation: String, Decodable {
            case branded
            case native
        }

        struct Fixtures: Decodable {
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

        let name: String
        let fixtures: Fixtures
        let presentation: Presentation
        var id: String { name }

        private enum CodingKeys: String, CodingKey {
            case name, fixtures, presentation
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            name = try container.decode(String.self, forKey: .name)
            fixtures = try container.decode(Fixtures.self, forKey: .fixtures)
            presentation = try container.decodeIfPresent(Presentation.self, forKey: .presentation) ?? .branded
        }
    }

    let stories: [Story]

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        stories = try container.decode([Story].self, forKey: .stories)
        guard !stories.isEmpty, Set(stories.map(\.id)).count == stories.count else {
            throw DecodingError.dataCorruptedError(
                forKey: .stories, in: container,
                debugDescription: "Use at least one story and give each story a unique name."
            )
        }
    }

    private enum CodingKeys: String, CodingKey {
        case stories
    }
}

struct StoryPlayback {
    private(set) var storyID: String?
    private(set) var count = 0
    private(set) var lastEvent: String?

    init(stories: [ButtonStories.Story], requestedStory: String?) {
        storyID = stories.first(where: { $0.id == requestedStory })?.id ?? stories.first?.id
    }

    mutating func select(_ id: String?) {
        guard storyID != id else { return }
        storyID = id
        count = 0
        lastEvent = nil
    }

    // Record every event received from the generated control so the preview
    // exposes an unexpected dispatch even in a story that should be inert.
    mutating func record(_ event: String) {
        count += 1
        lastEvent = event
    }
}
