### Validate the C# Board VM row in Kiln's parser and planner

Add focused regression tests for a candidate C# Board VM consumer row. The tests parse a hand-constructed row through the exported legacy graph parser, then verify declared static paths and TestBootstrap globs alter the C# target key while unrelated and lookalike paths do not. They do not exercise production graph emission or run a native Kiln target.
