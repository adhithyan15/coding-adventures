"""What a release job holding ``contents: write`` may do: an allowlist.

Such a job can replace the files users download. Every program it runs shares
that power, so this module lists what may run and refuses everything else,
including shell it does not understand.

A ``run:`` script is read in two passes, much as a compiler would:

1. ``lex`` turns the text into words and operators. Command substitutions
   (``$(...)``, ``<(...)``, backticks) are lexed too, so what hides inside a
   string is checked like any other command.
2. ``check_script`` walks the tokens, finds each command word and looks it up
   in ``COMMANDS``. A few commands that can run programs or write files have
   their arguments checked as well.

It reads a small, plain subset of bash, not all of it. That is deliberate: the
publish jobs need little, and anything unusual belongs in a reviewed script
under ``code/scripts``. It checks the workflow text, not what those scripts do.
"""

from __future__ import annotations

import re
from collections.abc import Iterator
from dataclasses import dataclass, field


class Unreadable(Exception):
    """The script uses something this reader does not classify."""


@dataclass(eq=False)
class Word:
    raw: str = ""  # as written
    text: str = ""  # quotes removed; ``$name`` left as written
    expands: bool = False  # contains $..., `...` or <(...)
    subs: list[list] = field(default_factory=list)  # nested token lists

    @property
    def plain(self) -> bool:
        return self.raw == self.text and not self.expands


# ---------------------------------------------------------------- the lexer

#: Longest first, so ``&&`` wins over ``&``.
OPERATORS = (";;", "&&", "||", ">>", ">&", "<&", ";", "&", "|", "(", ")", "<", ">")


def lex(source: str, start: int = 0, nested: bool = False) -> tuple[list, int]:
    """Tokens of ``source`` from ``start``; ``nested`` stops at an extra ``)``.

    A token is a ``Word`` or an operator string (newline included).
    """
    tokens: list = []
    heredocs: list[str] = []
    depth = 0
    i = start
    while i < len(source):
        char = source[i]
        if char in " \t":  # not \r: bash keeps it inside the word
            i += 1
        elif source.startswith("\\\n", i):
            i += 2
        elif char == "#":
            end = source.find("\n", i)
            i = len(source) if end < 0 else end
        elif char == "\n":
            tokens.append("\n")
            i += 1
            while heredocs:  # the body is data, up to its delimiter line
                i = skip_heredoc(source, i, heredocs.pop(0))
        elif source.startswith("<<", i):
            match = re.compile(r"<<[ \t]*(['\"])(\w+)\1").match(source, i)
            if match is None:
                raise Unreadable("only a quoted here-document (<<'EOF') is read")
            heredocs.append(match[2])
            i = match.end()
        elif source.startswith(("<(", ">("), i):
            inner, end = lex(source, i + 2, nested=True)
            if source[end : end + 1] not in ("", " ", "\t", "\n", ";", "&", "|", ")"):
                raise Unreadable("text joined to a process substitution")
            tokens.append(Word(source[i:end], source[i:end], True, [inner]))
            i = end
        elif source.startswith("((", i):
            raise Unreadable("arithmetic ((...)) is not read")
        elif operator := next((o for o in OPERATORS if source.startswith(o, i)), ""):
            if operator == ")" and nested and depth == 0:
                return tokens, i + 1
            depth += {"(": 1, ")": -1}.get(operator, 0)
            tokens.append(operator)
            i += len(operator)
        else:
            word, i = lex_word(source, i)
            tokens.append(word)
    if nested or heredocs:
        raise Unreadable("unterminated substitution or here-document")
    return tokens, i


def skip_heredoc(source: str, start: int, delimiter: str) -> int:
    i = start
    while i < len(source):
        end = source.find("\n", i)
        end = len(source) if end < 0 else end
        if source[i:end] == delimiter:
            return end + 1
        i = end + 1
    raise Unreadable(f"here-document {delimiter!r} never ends")


def lex_word(source: str, start: int) -> tuple[Word, int]:
    word = Word()
    i = start
    quoted = False
    while i < len(source):
        char = source[i]
        if not quoted and char in " \t\n;&|()<>":
            break
        if char == '"':
            quoted = not quoted
            i += 1
        elif char == "'" and not quoted:
            end = source.find("'", i + 1)
            if end < 0:
                raise Unreadable("unterminated quote")
            add_literal(word, source[i + 1 : end])
            i = end + 1
        elif char == "\\":
            escaped = source[i + 1 : i + 2]
            if escaped != "\n":
                add_literal(word, escaped)
            i += 2
        elif char == "$":
            i = lex_dollar(source, i, word, quoted)
        elif char == "`":
            end = source.find("`", i + 1)
            if end < 0 or "\\" in source[i:end]:
                raise Unreadable("unreadable backtick substitution")
            word.subs.append(lex(source[i + 1 : end])[0])
            word.expands = True
            word.text += source[i : end + 1]
            i = end + 1
        else:
            word.text += char
            i += 1
    if quoted:
        raise Unreadable("unterminated quote")
    word.raw = source[start:i]
    return word, i


def add_literal(word: Word, text: str) -> None:
    """Quoted text that looks like a substitution can still run one later.

    ``[[ 'a[$(cmd)]' -eq 0 ]]`` evaluates the string as arithmetic and runs
    ``cmd``, so such text is refused wherever it is written.
    """
    if "$(" in text or "`" in text:
        raise Unreadable("quoted text containing $( or a backtick")
    word.text += text


def lex_dollar(source: str, i: int, word: Word, quoted: bool) -> int:
    """Read what follows ``$`` and return the next position."""
    after = source[i + 1 : i + 2]
    if source.startswith("$((", i) or (after in {"'", '"'} and not quoted):
        raise Unreadable("$((...)), $'...' and $\"...\" are not read")
    if after == "(":
        inner, end = lex(source, i + 2, nested=True)
        word.subs.append(inner)
    elif after == "{":
        end = i + 2
        while end < len(source) and source[end] != "}":
            if source[end] == "$":
                end = lex_dollar(source, end, word, quoted)
            elif source[end] in "'\"`\\{":
                raise Unreadable("quoting or nesting inside ${...}")
            else:
                end += 1
        inside = source[i + 2 : end]
        if end >= len(source) or inside.startswith("!") or re.search(r"@\w$", inside):
            raise Unreadable("unterminated, indirect or transforming ${...}")
        end += 1
    else:
        end = i + 1
        name = re.compile(r"\w+|[?#@*!$-]").match(source, end)
        end = name.end() if name else end
    word.expands = True
    word.text += source[i:end]
    return end


# ------------------------------------------------------------- the commands

#: Commands whose arguments cannot run a program or write a file by themselves.
FREE_COMMANDS = {
    "basename",
    "cat",
    "cut",
    "diff",
    "echo",
    "exit",
    "grep",
    "ls",
    "set",
    "sha256sum",
    "true",
}
#: Commands whose arguments are checked in ``argument_problem``.
CHECKED_COMMANDS = {
    "[",
    "cd",
    "cp",
    "find",
    "gh",
    "git",
    "mapfile",
    "mkdir",
    "printf",
    "python",
    "python3",
    "sort",
    "test",
    "xargs",
}
#: ``[[`` and the control words are shell syntax, handled by the walker.
COMMANDS = FREE_COMMANDS | CHECKED_COMMANDS

GH_SUBCOMMANDS = {
    ("release", "create"),
    ("release", "edit"),
    ("release", "upload"),
    ("release", "view"),
    ("release", "list"),
    ("pr", "list"),
}
#: The only endpoints ``gh api`` may reach: creating and reading the tag.
GH_API_ENDPOINT = re.compile(r"repos/\$REPOSITORY/git/(refs|ref/tags/\$RELEASE_TAG)")
FIND_ACTS = {"-exec", "-execdir", "-ok", "-okdir", "-delete"}
FIND_ACTS |= {"-fprint", "-fprint0", "-fprintf", "-fls"}
SCRIPT = re.compile(r"code/scripts/\w+\.py")
ARITHMETIC = {"-eq", "-ne", "-lt", "-le", "-gt", "-ge"}
CONTROL = {"if", "then", "elif", "else", "fi", "while", "until", "do", "done"}
CONTROL |= {"!", "{", "}"}
REDIRECTS = {"<", ">", ">>", ">&", "<&"}
ASSIGNMENT = re.compile(r"([A-Za-z_]\w*)\+?=")


def safe_path(path: str) -> bool:
    """A literal relative path that cannot reach the checkout's code."""
    parts = [part for part in path.strip().split("/") if part not in ("", ".")]
    return (
        bool(parts)
        and not path.strip().startswith(("/", "~"))
        and "$" not in path
        and ".." not in parts
        and not set("*?[{") & set(parts[0])
        and parts[0].lower() not in {"code", ".git", ".github"}
    )


def safe_target(word: Word) -> bool:
    return not word.expands and safe_path(word.text)


def argument_problem(command: str, args: list[Word]) -> str | None:
    """Why this command's arguments are refused, or ``None``."""
    texts = [word.text for word in args]
    literal = not any(word.expands for word in args)
    if command in {"python", "python3"}:
        ok = len(args) >= 2 and args[0].raw == "-I" and args[1].plain
        if not (ok and SCRIPT.fullmatch(texts[1])):
            return "only `python3 -I code/scripts/<file>.py` may run Python"
    elif command == "gh":
        return gh_problem(args)
    elif command == "git":
        head = ["ls-remote", "--exit-code", "--tags", "origin"]
        tags = texts[:4] == head and len(texts) == 5 and texts[4].startswith("refs/")
        # A re-run asks where main is now before it publishes. Read-only.
        main = literal and texts == ["ls-remote", "origin", "refs/heads/main"]
        if not (tags or main):
            return (
                "git may only `ls-remote --exit-code --tags origin refs/...` "
                "or `ls-remote origin refs/heads/main`"
            )
    elif command == "find":
        if not literal or FIND_ACTS & set(texts) or any(word.raw[:1] in "*?" for word in args):
            return "find takes literal arguments and no action that runs or writes"
    elif command == "sort":
        if not set(texts) <= {"-z", "-k2"}:
            return "sort reads standard input, with -z or -k2 only"
    elif command == "mapfile":
        if texts[:1] != ["-t"] or not re.fullmatch(r"-t [a-z_]+", " ".join(texts)):
            return "mapfile may only be `mapfile -t <name>`"
    elif command == "xargs":
        if [word.raw for word in args] != ["-0", "sha256sum"]:
            return "xargs may only be `xargs -0 sha256sum`"
    elif command == "printf":
        if not args or args[0].expands or texts[0].startswith("-"):
            return "printf needs a literal format and no options"
    elif command in {"test", "["}:
        if {"-v", "-R"} & set(texts):
            return "test -v/-R evaluates its operand"
    elif command == "cp":
        sources_ok = all(w.text[:1] != "-" and w.raw[:1] not in "*?" for w in args)
        if len(args) < 2 or not sources_ok or not safe_target(args[-1]):
            return "cp takes no options and a literal destination outside code/"
    elif command == "mkdir":
        names = [word for word in args if word.raw != "-p"]
        if not names or not all(safe_target(word) for word in names):
            return "mkdir takes -p and literal directories outside code/"
    elif command == "cd":
        if len(args) != 1 or not safe_target(args[0]):
            return "cd takes one literal directory outside code/"
    return None


def gh_problem(args: list[Word]) -> str | None:
    texts = [word.text for word in args]
    if tuple(texts[:2]) in GH_SUBCOMMANDS and all(w.plain for w in args[:2]):
        return None
    if texts[:1] != ["api"]:
        return f"gh {' '.join(texts[:2])} is not an allowed gh command"
    endpoints = []
    rest = iter(texts[1:])
    for text in rest:
        if text in {"--method", "-f", "--jq"}:
            next(rest, None)
        else:
            endpoints.append(text)
    if len(endpoints) != 1 or not GH_API_ENDPOINT.fullmatch(endpoints[0]):
        return "gh api may only create or read the release tag"
    return None


def test_expression_problem(words: list[Word]) -> str | None:
    """``[[ ]]`` evaluates arithmetic operands, which can run commands."""
    for index, word in enumerate(words):
        if word.text in {"-v", "-R"}:
            return "[[ -v/-R ]] evaluates its operand"
        if word.text in ARITHMETIC:
            operands = words[max(index - 1, 0) : index] + words[index + 1 : index + 2]
            for operand in operands:
                if not re.fullmatch(r"\d+|\$\?|\$\{?[a-z_]+\}?", operand.text):
                    return "[[ ]] arithmetic takes numbers and lowercase variables"
    return None


# --------------------------------------------------------------- the walker


def check_tokens(tokens: list) -> Iterator[str]:
    """Yield a message for each command or construct that is not allowed."""
    for token in tokens:
        if isinstance(token, Word):
            for inner in token.subs:
                yield from check_tokens(inner)

    queue = list(tokens)
    cases = 0
    pattern = False  # inside ``case``, expecting ``pat)``

    def take() -> object:
        return queue.pop(0) if queue else None

    def redirect(operator: str) -> Iterator[str]:
        target = take()
        if not isinstance(target, Word):
            raise Unreadable(f"redirection {operator} without a target")
        if operator.startswith("<"):
            return
        if operator == ">&" and target.raw.isdigit():
            return
        if target.raw != "/dev/null" and not safe_target(target):
            yield f"must not write to {target.raw}"

    while queue:
        token = take()
        if isinstance(token, str):
            if token in REDIRECTS:
                yield from redirect(token)
            elif token == "&":
                yield "must not start background commands"
            elif token == ";;":
                if not cases:
                    raise Unreadable(";; outside case")
                pattern = True
            continue
        if pattern:
            if token.raw == "esac":
                cases -= 1
                pattern = False
                continue
            while queue and queue[0] != ")":
                take()
            take()
            pattern = False
        elif token.raw in CONTROL:
            continue
        elif token.raw == "for":
            name = take()
            if not (isinstance(name, Word) and name.raw.islower()):
                raise Unreadable("for needs a lowercase variable name")
            while queue and queue[0] not in {"\n", ";"}:
                take()
        elif token.raw == "case":
            take()  # the subject
            while queue and queue[0] == "\n":
                take()
            keyword = take()
            if not (isinstance(keyword, Word) and keyword.raw == "in"):
                raise Unreadable("case without in")
            cases += 1
            pattern = True
            while queue and queue[0] == "\n":
                take()
        elif token.raw == "esac" and cases:
            cases -= 1
        elif token.raw == "[[":
            words = []
            while (part := take()) is not None:
                if isinstance(part, Word):
                    if part.raw == "]]":
                        break
                    words.append(part)
            else:
                raise Unreadable("[[ without ]]")
            if problem := test_expression_problem(words):
                yield problem
        elif token.raw == "LC_ALL=C" and queue and getattr(queue[0], "raw", 0) == "sort":
            continue  # the one environment prefix: a byte-order sort
        elif match := ASSIGNMENT.match(token.raw):
            # Uppercase names include PATH, BASH_ENV and LD_PRELOAD.
            if not re.fullmatch(r"[a-z_][a-z0-9_]*", match[1]):
                yield f"must not assign {match[1]} (lowercase names only)"
            if token.raw == match[0] and queue and queue[0] == "(":
                while (part := take()) != ")":
                    if part is None:
                        raise Unreadable("unterminated array")
            after = queue[0] if queue else "\n"
            if isinstance(after, Word):
                yield f"must not prefix a command with {match[1]}="
        else:
            command = token.raw
            if not (token.plain and command in COMMANDS):
                yield f"must not run {command!r}"
            args: list[Word] = []
            while queue:
                if isinstance(queue[0], Word):
                    args.append(take())
                elif queue[0] in REDIRECTS:
                    operator = take()
                    # ``2>file``: the digit is a descriptor, not an argument.
                    if args and args[-1].raw.isdigit() and operator != "<":
                        args.pop()
                    yield from redirect(operator)
                elif queue[0] == "(":
                    raise Unreadable(f"{command} followed by (: functions are not read")
                else:
                    break
            checked = token.plain and command in CHECKED_COMMANDS
            if checked and (problem := argument_problem(command, args)):
                yield problem
    if cases:
        raise Unreadable("case without esac")


def check_script(script: str) -> list[str]:
    """Every reason this ``run:`` script may not run beside a write token."""
    if "${{" in script:
        return ["must not paste ${{ }} into a script; pass values through env"]
    # Bash joins continued lines before reading words, so one that touches a
    # word could assemble a command or a $( from two harmless halves.
    if re.search(r"(?<![ \t])\\\n", script):
        return ["has a line continuation that does not follow a space"]
    try:
        return list(check_tokens(lex(script)[0]))
    except (Unreadable, RecursionError) as error:
        return [f"has shell this check cannot classify: {error}"]


# ----------------------------------------------------------- steps and jobs

#: The only actions a release write job may use, with the inputs each may take.
ACTION_INPUTS = {
    "actions/checkout": {"ref", "persist-credentials", "sparse-checkout"},
    "actions/download-artifact": {"name", "path", "pattern", "merge-multiple"},
    "actions/setup-python": {"python-version"},
    # Pushes already-built files; still subject to the third-party list.
    "peaceiris/actions-gh-pages": {
        "github_token",
        "publish_dir",
        "destination_dir",
        "keep_files",
    },
}
#: Environment names that change which programs or code a step runs.
HIJACKING_ENV = re.compile(
    r"PATH|BASH_ENV|ENV|SHELLOPTS|BASHOPTS|IFS|HOME|XDG_CONFIG_HOME|GH_CONFIG_DIR|"
    r"(LD_|DYLD_|PYTHON|GIT_|BASH_FUNC).*"
)


def settings_problems(holder: dict) -> Iterator[str]:
    """``shell``, ``working-directory`` and ``env`` of a step or defaults."""
    if holder.get("shell", "bash") != "bash":
        yield f"must use shell: bash, not {holder['shell']!r}"
    directory = holder.get("working-directory")
    if directory is not None and not safe_path(str(directory)):
        yield f"must not work in {directory!r}"
    env = holder.get("env") or {}
    if not isinstance(env, dict):
        yield "env must be written out, not computed"
        return
    for name in env:
        if HIJACKING_ENV.fullmatch(str(name).upper()):
            yield f"must not set {name}"


def step_problems(step: dict) -> Iterator[str]:
    """What one step of a release write job does that it must not."""
    yield from settings_problems(step)
    if "uses" not in step:
        yield from check_script(str(step.get("run", "")))
        return
    action = str(step["uses"]).partition("@")[0].lower()
    options = step.get("with") or {}
    if action not in ACTION_INPUTS:
        yield f"must not use {action}"
        return
    for key in sorted(set(options) - ACTION_INPUTS[action]):
        yield f"{action} must not set {key}"
    if action == "actions/checkout":
        if options.get("persist-credentials") is not False:
            yield "checkout must set persist-credentials: false"
        if str(options.get("sparse-checkout", "")).split() != ["code/scripts"]:
            yield "checkout must be sparse-checkout: code/scripts only"
    elif action == "actions/download-artifact":
        if not safe_path(str(options.get("path", "")).strip()):
            yield "download-artifact needs its own directory as path"


def job_problems(workflow: dict, job: dict) -> Iterator[str]:
    """Every problem with one release write job."""
    if "uses" in job:
        yield "must not call a reusable workflow"
    for key in ("container", "services"):
        if key in job:
            yield f"must not set {key}"
    for holder in (workflow, job):
        yield from settings_problems({"env": holder.get("env")})
        yield from settings_problems((holder.get("defaults") or {}).get("run") or {})
    for step in job.get("steps") or []:
        yield from step_problems(step)
