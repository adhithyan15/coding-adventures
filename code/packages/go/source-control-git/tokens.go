package gitadapter

// # Stable tokens
//
// Every fixed string git reads or writes lives here: the arguments and
// environment the adapter passes to git, and the status letters git prints.
// These are git's protocol, not messages for people, so they are never
// translated. Sentences for people live in messages.go.

// nullDevice is the empty file git reads in place of global configuration
// and hooks. Git for Windows maps this spelling to NUL itself, so one
// spelling serves every platform.
const nullDevice = "/dev/null"

// hardenedEnv is the fixed part of the environment git runs with. Nothing is
// inherited from the host: the Runner must pass exactly the adapter's list,
// which is this plus GIT_CEILING_DIRECTORIES (see ceilingVar).
//
//	GIT_CONFIG_NOSYSTEM     skip /etc/gitconfig
//	GIT_CONFIG_GLOBAL       skip ~/.gitconfig
//	GIT_OPTIONAL_LOCKS      do not write the index while reading
//	GIT_TERMINAL_PROMPT     never stop to ask for a password
//	GIT_PAGER               never start a pager
//	LC_ALL                  the same output in every locale
//	GIT_NO_LAZY_FETCH       in a partial clone, never fetch a missing object:
//	                        a fetch runs programs the repository's config
//	                        names (remote.*.uploadpack, core.sshCommand,
//	                        credential helpers). A missing object becomes a
//	                        git failure, so the port falls back.
//	GIT_ALLOW_PROTOCOL      empty: no transport is allowed at all, a second
//	                        lock on the same door that older gits also honour
//	                        and that repository config cannot override
//	GIT_NO_REPLACE_OBJECTS  refs/replace/* cannot swap which trees are compared
var hardenedEnv = []string{
	"GIT_CONFIG_NOSYSTEM=1",
	"GIT_CONFIG_GLOBAL=" + nullDevice,
	"GIT_OPTIONAL_LOCKS=0",
	"GIT_TERMINAL_PROMPT=0",
	"GIT_PAGER=cat",
	"LC_ALL=C",
	"GIT_NO_LAZY_FETCH=1",
	"GIT_ALLOW_PROTOCOL=",
	"GIT_NO_REPLACE_OBJECTS=1",
}

// ceilingVar stops git from walking above RepoRoot to find a repository: it
// is set to RepoRoot's parent, so if RepoRoot is not itself a repository,
// git fails instead of answering about some enclosing one.
const ceilingVar = "GIT_CEILING_DIRECTORIES="

// diffArgsBefore and diffArgsAfter surround the range argument. Each option
// closes a door that the repository's own .git/config could otherwise open:
//
//	-c core.fsmonitor=false     do not run a file-system monitor program
//	-c core.hooksPath=…         no hooks
//	--no-ext-diff               do not run diff.external or a diff driver
//	--no-textconv               do not run a textconv filter
//	--no-renames                report renames as a deletion and an addition
//	--no-relative               paths from the repository root, always
//	--ignore-submodules=none    a changed submodule is a changed path
//	-O /dev/null                ignore diff.orderFile (it names a file to read)
//	--name-status -z            one status and path per NUL-ended field
//	--end-of-options            nothing after this is read as an option
var diffArgsBefore = []string{
	"--no-pager",
	"-c", "core.fsmonitor=false",
	"-c", "core.hooksPath=" + nullDevice,
	"diff",
	"--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--no-relative",
	"--ignore-submodules=none",
	"-O" + nullDevice,
	"--name-status", "-z",
	"--end-of-options",
}

var diffArgsAfter = []string{"--"}

// rangeSeparator asks git for changes on the second revision since the
// point it shares with the first (their merge base).
const rangeSeparator = "..."

// Status letters git prints in --name-status output.
const (
	statusAdded       = 'A'
	statusModified    = 'M'
	statusDeleted     = 'D'
	statusTypeChanged = 'T'
	statusRenamed     = 'R'
	statusCopied      = 'C'
)

// unknownCode spells any enum value outside its range.
const unknownCode = "unknown"

// Problem codes, used by Problem.String and in log records.
var problemCodes = [...]string{
	ProblemNone:              "none",
	ProblemInvalidConfig:     "invalid-config",
	ProblemInvalidRevision:   "invalid-revision",
	ProblemIncompleteQuery:   "incomplete-query",
	ProblemRunFailed:         "run-failed",
	ProblemNonZeroExit:       "non-zero-exit",
	ProblemOutputTooLarge:    "output-too-large",
	ProblemMalformedOutput:   "malformed-output",
	ProblemUnsupportedStatus: "unsupported-status",
	ProblemPathRefused:       "path-refused",
}
