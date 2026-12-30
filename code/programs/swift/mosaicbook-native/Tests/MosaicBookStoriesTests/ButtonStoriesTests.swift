import Foundation
import XCTest
@testable import MosaicBookStories

final class ButtonStoriesTests: XCTestCase {
    private func catalogue(_ stories: String) throws -> ButtonStories {
        try JSONDecoder().decode(ButtonStories.self, from: Data(
            "{\"stories\": \(stories)}".utf8
        ))
    }

    func testPlaybackShowsDispatchedActionsAndResetsOnStoryChange() throws {
        let stories = try catalogue("""
        [
            {"name":"Primary","fixtures":{"label":"Primary","variant":"primary","size":"md"}},
            {"name":"Disabled","fixtures":{"label":"Disabled","disabled":true}}
        ]
        """).stories
        var playback = StoryPlayback(stories: stories, requestedStory: "Primary")

        XCTAssertEqual(playback.storyID, "Primary")
        XCTAssertNil(stories[0].fixtures.disabled)
        XCTAssertEqual(stories[0].fixtures.variant, .primary)
        XCTAssertEqual(stories[0].fixtures.size, .md)
        XCTAssertEqual(playback.count, 0)
        playback.record("onClick")
        playback.select("Primary")
        XCTAssertEqual(playback.count, 1)
        XCTAssertEqual(playback.lastEvent, "onClick")

        playback.select("Disabled")
        XCTAssertEqual(stories[1].fixtures.disabled, true)
        XCTAssertEqual(playback.storyID, "Disabled")
        XCTAssertEqual(playback.count, 0)
        XCTAssertNil(playback.lastEvent)

        // If a broken control emits an event in this story, expose it.
        playback.record("onClick")
        XCTAssertEqual(playback.count, 1)
    }

    func testRejectsAmbiguousStoriesAndIncorrectFixtureTypes() throws {
        XCTAssertThrowsError(try catalogue("[]"))
        XCTAssertThrowsError(try catalogue("""
        [{"name":"Duplicate","fixtures":{}},{"name":"Duplicate","fixtures":{}}]
        """))
        XCTAssertThrowsError(try catalogue("""
        [{"name":"Unknown variant","fixtures":{"variant":"giant"}}]
        """))
        XCTAssertThrowsError(try catalogue("""
        [{"name":"Disabled","fixtures":{"disabled":"true"}}]
        """))
        XCTAssertThrowsError(try catalogue("""
        [{"name":"Unknown presentation","presentation":"system","fixtures":{}}]
        """))
    }

    func testLaunchStoryFallsBackToFirstStory() throws {
        let stories = try catalogue("""
        [{"name":"Primary","fixtures":{}},{"name":"Disabled","fixtures":{"disabled":true}}]
        """).stories
        XCTAssertEqual(StoryPlayback(stories: stories, requestedStory: "Disabled").storyID, "Disabled")
        XCTAssertEqual(StoryPlayback(stories: stories, requestedStory: "Absent").storyID, "Primary")
        XCTAssertEqual(StoryPlayback(stories: stories, requestedStory: nil).storyID, "Primary")
    }

    func testNativeDefaultAndBrandedStoriesShareButtonContract() throws {
        let stories = try catalogue("""
        [
            {"name":"Native Default","presentation":"native","fixtures":{"label":"Save","disabled":false}},
            {"name":"Native Disabled","presentation":"native","fixtures":{"label":"Save","disabled":true}},
            {"name":"Branded","fixtures":{"label":"Save","variant":"primary","size":"md"}},
            {"name":"Branded Disabled","fixtures":{"label":"Save","variant":"primary","size":"md","disabled":true}}
        ]
        """).stories
        XCTAssertEqual(stories[0].presentation, .native)
        XCTAssertEqual(stories[0].fixtures.label, "Save")
        XCTAssertEqual(stories[0].fixtures.disabled, false)
        XCTAssertEqual(stories[1].fixtures.disabled, true)
        XCTAssertEqual(stories[2].presentation, .branded)
        XCTAssertEqual(stories[2].fixtures.label, "Save")
        XCTAssertEqual(stories[2].fixtures.variant, .primary)
        XCTAssertEqual(stories[2].fixtures.size, .md)
        XCTAssertEqual(stories[3].fixtures.label, "Save")
        XCTAssertEqual(stories[3].fixtures.disabled, true)
    }
}
