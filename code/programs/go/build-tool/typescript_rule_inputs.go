package main

// The TypeScript rule commands every build tool must generate (#24135)
// ====================================================================
//
// One fixture states the commands for ts_library and ts_binary. Each build
// tool's own test reads it, so a change to it must run all of them, or a tool
// could keep an old command unnoticed. The Go tool's test also evaluates the
// two rule files, so a change to either rule must run the Go tool.
//
//	changed                           runs
//	--------------------------------  ------------------------------------
//	the fixture                       every build tool that reads it
//	typescript_library/binary.star    the Go build tool
//
// Prefix matching would map neither to any of these packages.

const typescriptRuleCommandFixturePath = "code/specs/fixtures/typescript-rule-commands-v1/commands.json"

// typescriptRuleCommandReaderPaths are what every non-Go reader opens.
var typescriptRuleCommandReaderPaths = []string{typescriptRuleCommandFixturePath}

// typescriptRuleCommandGoPaths adds the rule files the Go test evaluates.
var typescriptRuleCommandGoPaths = []string{
	typescriptRuleCommandFixturePath,
	"code/packages/starlark/library-rules/typescript_library.star",
	"code/packages/starlark/program-rules/typescript_binary.star",
}

func isTypeScriptRuleCommandFixture(changed string) bool {
	return changed == typescriptRuleCommandFixturePath
}

func isTypeScriptRuleCommandGoInput(changed string) bool {
	for _, path := range typescriptRuleCommandGoPaths {
		if changed == path {
			return true
		}
	}
	return false
}
