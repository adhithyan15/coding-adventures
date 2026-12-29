import BuildToolCore
import Foundation
import Testing

struct StarlarkTests {
    @Test
    func evaluatesSimpleStarlarkBuild() throws {
        let content = """
        load("code/packages/starlark/library-rules/typescript_library.star", "ts_library")

        _targets = [
            ts_library(
                name = "arithmetic",
                srcs = ["src/**/*.ts", "tests/**/*.ts"],
                deps = ["typescript/logic-gates"],
                test_runner = "vitest",
            ),
        ]
        """

        let result = try StarlarkEvaluator.evaluateBuildContent(content)
        #expect(result.targets.count == 1)
        #expect(result.targets.first?.name == "arithmetic")
        #expect(result.targets.first?.deps == ["typescript/logic-gates"])
        #expect(
            StarlarkEvaluator.generateCommands(for: result.targets[0])
                == ["npm ci --quiet", "node node_modules/vitest/vitest.mjs run --coverage"]
        )
    }

    @Test
    func typeScriptCommandsMatchSharedFixture() throws {
        struct Fixture: Decodable {
            struct Case: Decodable {
                let rule: String
                let test_runner: String
                let commands: [String]
            }
            let cases: [Case]
        }
        // Tests/BuildToolCoreTests/<file> is six levels below code/.
        var code = URL(fileURLWithPath: #filePath)
        for _ in 0..<6 {
            code.deleteLastPathComponent()
        }
        let data = try Data(contentsOf: code.appendingPathComponent("specs/fixtures/typescript-rule-commands-v1/commands.json"))
        let fixture = try JSONDecoder().decode(Fixture.self, from: data)

        #expect(!fixture.cases.isEmpty)
        for entry in fixture.cases {
            let target = BuildTarget(rule: entry.rule, name: "pkg", testRunner: entry.test_runner)
            #expect(StarlarkEvaluator.generateCommands(for: target) == entry.commands)
        }
    }

    @Test
    func expandAffectedSetIncludesPrerequisites() {
        let graph = DirectedGraph()
        graph.addEdge(from: "swift/trig", to: "swift/point2d")
        graph.addEdge(from: "swift/point2d", to: "swift/arc2d")

        let expanded = BuildTool.expandAffectedSetWithPrereqs(graph, affectedSet: ["swift/arc2d"])
        #expect(expanded == ["swift/trig", "swift/point2d", "swift/arc2d"])
    }
}
