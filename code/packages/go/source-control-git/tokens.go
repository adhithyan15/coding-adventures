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
//	GIT_GRAFT_FILE          /dev/null: .git/info/grafts cannot rewrite a
//	                        commit's parents, which would move the merge
//	                        base forward and drop committed changes
//
// GIT_TEST_COMMIT_GRAPH, which the other hardened gits pin to 0 so an
// inherited value cannot re-enable the commit-graph, is not needed here:
// nothing is inherited.
//
// With the shallow check below, these cover what repository configuration
// and info files can do. A .git rewritten outright (refs, packed-refs,
// loose objects, pack indexes, multi-pack-index, alternates) can still make
// the answer say less; what holds even then is that git starts no program
// and fetches nothing.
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
	"GIT_GRAFT_FILE=" + nullDevice,
}

// ceilingVar stops git from walking above RepoRoot to find a repository: it
// is set to RepoRoot's parent, so if RepoRoot is not itself a repository,
// git fails instead of answering about some enclosing one.
const ceilingVar = "GIT_CEILING_DIRECTORIES="

// globalArgs come before every git command the adapter runs. Each closes a
// door that the repository's own .git/config or info files could otherwise
// open:
//
//	-c core.fsmonitor=false     do not run a file-system monitor program
//	-c core.hooksPath=…         no hooks
//	-c core.commitGraph=false   ignore .git/objects/info/commit-graph: git
//	                            takes the parents of commits it walks from
//	                            it without checking its checksum, so a
//	                            forged one moves the merge base and drops
//	                            committed changes
//	-c advice.graftFileDeprecated=false
//	                            GIT_GRAFT_FILE makes git print a hint on
//	                            every call otherwise
var globalArgs = []string{
	"--no-pager",
	"-c", "core.fsmonitor=false",
	"-c", "core.hooksPath=" + nullDevice,
	"-c", "core.commitGraph=false",
	"-c", "advice.graftFileDeprecated=false",
}

// diffArgsBefore and diffArgsAfter surround the range argument:
//
//	--no-color                  no escape codes around the paths
//	--no-ext-diff               do not run diff.external or a diff driver
//	--no-textconv               do not run a textconv filter
//	--no-renames                report renames as a deletion and an addition
//	--no-relative               paths from the repository root, always
//	--ignore-submodules=none    a changed submodule is a changed path
//	-O /dev/null                ignore diff.orderFile (it names a file to read)
//	--name-status -z            one status and path per NUL-ended field
//	--end-of-options            nothing after this is read as an option
var diffArgsBefore = []string{
	"diff",
	"--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--no-relative",
	"--ignore-submodules=none",
	"-O" + nullDevice,
	"--name-status", "-z",
	"--end-of-options",
}

var diffArgsAfter = []string{"--"}

// # The shallow check
//
// A shallow repository lists, in .git/shallow, commits whose parents git
// must pretend do not exist. No setting turns that off. A cut can make a
// commit on the branch look unrelated to the base, so git picks an older
// merge base (or none), and changes that were committed drop out of
// FROM...TO while git still exits 0. An honest shallow CI clone can do the
// same by accident.
//
// So before the diff, the adapter asks git whether the repository is
// shallow, and refuses to answer unless git says exactly shallowNo. An
// older git that does not know the option echoes it back, which is not
// shallowNo either. An empty .git/shallow still counts as shallow; a
// malformed one makes git fail. Every path that is not a plain "no" ends in
// a Problem, and the port falls back to building everything. The check and
// the diff are two reads of .git; only something rewriting .git between
// them could split them, and that is already outside what these settings
// cover (see hardenedEnv).
var shallowArgs = []string{"rev-parse", "--is-shallow-repository"}

// shallowNo and shallowYes are git's whole answers to the shallow check.
const (
	shallowNo  = "false\n"
	shallowYes = "true\n"
)

// shallowMaxStdout gives the shallow check one byte beyond its longest
// valid answer, so a longer answer is seen and refused.
const shallowMaxStdout = len(shallowNo) + 1

// # The shared-point check
//
// Only after the diff exits non-zero, the adapter asks whether the two
// revisions share any point in history:
//
//	merge-base --end-of-options FROM TO
//
// Git exits 1 and prints nothing when they share none (an orphan branch, an
// unrelated import), prints one object id and exits 0 when they do, and
// exits 128 when it cannot tell (an unknown revision, a missing object).
// Only the first answer lets the adapter compare To with From directly.
var sharedPointArgs = []string{"merge-base", "--end-of-options"}

// noSharedPointExit is git merge-base's exit status for "no merge base".
const noSharedPointExit = 1

// sharedPointMaxStdout gives the check one byte beyond its longest valid
// answer: a SHA-256 object id (64 hex digits) and a newline.
const sharedPointMaxStdout = 64 + 1 + 1

// # The readable-history check
//
// Git's "no merge base" answer is only as good as git's walk. Before git
// 2.45, merge-base that cannot read a commit on the way (a deleted loose
// object, a damaged pack) treats it as having no parents, prints "error:
// Could not read …", and exits 1 exactly as for unrelated histories. The
// direct diff would then compare To with From's tip and silently drop the
// changes To shares with From's later commits. So, before trusting that
// answer, the adapter walks both histories in full:
//
//	rev-list --count --end-of-options FROM TO --
//
// A commit it cannot read makes git exit 128 ("Failed to traverse parents
// of commit …"). Only exit 0 with a bare count and nothing on standard error
// counts as proof. The walk reads every commit reachable from both
// revisions, which is affordable because it runs only on this rare path.
var historyArgs = []string{"rev-list", "--count", "--end-of-options"}

var historyArgsAfter = []string{"--"}

// historyMaxStdout gives the check one byte beyond its longest valid
// answer: a count of up to 19 decimal digits (more commits than any
// repository holds) and a newline.
const historyMaxStdout = 19 + 1 + 1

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
	ProblemShallowRepository: "shallow-repository",
}
