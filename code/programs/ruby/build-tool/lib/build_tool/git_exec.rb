# frozen_string_literal: true

# git_exec.rb -- the build tool's one way to start git
# =====================================================
#
# Why one door
# ------------
#
# A repository's own configuration file, `.git/config`, can name programs
# for git to run while it only *reads*:
#
#   diff.external, diff.<driver>.command   an external diff program
#   diff.<driver>.textconv                  a filter run on each file's
#                                           content
#   filter.<driver>.clean / process         run on working-tree files whose
#                                           cached stat looks stale
#   core.fsmonitor                          a file-system monitor program
#   remote.<name>.uploadpack, core.sshCommand, credential helpers,
#   core.alternateRefsCommand               run by a fetch; a partial clone
#                                           fetches a missing object on
#                                           demand during a diff
#
# It can also change *what* git prints while git still exits 0:
# color.diff=always, a "-diff" attribute, diff.relative, or core.worktree
# aimed at a parent directory all turn a real change into "nothing here".
# An earlier build step with write access to the checkout could plant any of
# these (issues #21793 and #21847). This module is the only place the build
# tool starts git, so no call site can forget the hardening.
#
# How
# ---
#
# Every command gets, before the subcommand:
#
#   --no-pager
#   --work-tree=.                     the command's directory is the work
#                                     tree: core.worktree cannot move it to
#                                     a parent and empty every answer
#                                     (callers always pass the repo root)
#   -c core.fsmonitor=false           no file-system monitor program
#   -c core.hooksPath=/dev/null       no hooks
#   -c diff.submodule=short           no child diff inside a submodule
#   -c core.alternateRefsCommand=     blanked fetch-time programs: a second
#   -c credential.helper=             layer, should a fetch ever get through
#   -c core.askPass=
#   -c core.commitGraph=false         a planted .git/objects/info/commit-graph
#                                     cannot swap the root tree (or the
#                                     parents) git uses for a commit, which
#                                     would make the diff between two commit
#                                     ids list fewer files
#   -c advice.graftFileDeprecated=false
#                                     GIT_GRAFT_FILE (below) makes git print
#                                     a deprecation hint on every call
#
# Command-line -c settings outrank every configuration file and reach the
# child processes git starts (through GIT_CONFIG_PARAMETERS). A diff also
# gets, right after "diff":
#
#   --no-ext-diff --no-textconv     no external diff, no content filter
#   --submodule=short               no child diff inside a submodule
#   --ignore-submodules=none        config cannot hide a changed submodule
#   --no-color --text               color or a binary attribute cannot hide
#                                   the changed lines
#   --no-relative                   diff.relative cannot narrow the answer
#   --inter-hunk-context=0          diff.interHunkContext cannot fuse nearby
#                                   hunks, which would turn the unchanged
#                                   lines between them into context a hunk
#                                   classifier reads as the hunk's toolchain
#
# The environment is built from nothing (issue #22382), not inherited: a
# caller's GIT_DIR, GIT_WORK_TREE, GIT_INDEX_FILE, GIT_CONFIG_PARAMETERS or
# GIT_EXEC_PATH cannot redirect a pass or start a program. It holds exactly:
#
#   GIT_CONFIG_NOSYSTEM=1      skip /etc/gitconfig
#   GIT_CONFIG_GLOBAL=/dev/null
#                              skip ~/.gitconfig
#   GIT_PAGER=cat              never start a pager
#   LC_ALL=C                   untranslated messages, byte-order sorting
#   GIT_CEILING_DIRECTORIES=<parent of the resolved repository root>
#                              git never walks above the root looking for a
#                              repository; a parent holding ":" or ";" is
#                              refused, because git splits the list there
#   GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
#   GIT_ALLOW_PROTOCOL=        (empty) no transport at all, on every git
#   GIT_TERMINAL_PROMPT=0      never wait for a password
#   GIT_OPTIONAL_LOCKS=0       do not write the index while reading
#   GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
#   GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
#                              which would move the merge base forward and
#                              hide committed changes from the change list
#   GIT_TEST_COMMIT_GRAPH=0    the commit-graph stays off over
#                              core.commitGraph
#   SYSTEMROOT                 on Windows only, copied from the build tool's
#                              own environment (Windows sockets need it; Go's
#                              os/exec adds it the same way)
#
# These cover what repository configuration and info files can do. They are
# not a defence against someone who can rewrite .git outright: refs,
# packed-refs and loose objects (git does not re-hash an object it reads)
# can make any diff say less. What stays true even then is that git starts
# no program and fetches nothing.
#
# No fetch at all, not even over https: the repository chooses a fetch's
# destination, and its http.* keys steer the session (http.cookieFile with
# http.saveCookies overwrites a file; http.curloptResolve with
# http.sslVerify=false sends the operator's credentials elsewhere). When a
# blob is missing the diff fails, and callers build more, never less.
#
# Only two entry points exist:
#
#   diff_commits(root, base, head, *options, paths:, merge_base:)
#       Resolves each side to a commit id (rev-parse --verify --quiet
#       --end-of-options <rev>^{commit}), takes the merge base itself, and
#       runs "diff <options> <id> <id> -- <paths>" with options from a fixed
#       list. A diff against the working tree or the index would run
#       filter.<driver>.clean, and no -c setting can blank every driver
#       name; with two object ids, no spelling of a revision or option can
#       reach the working tree.
#   run_git(root, subcommand, *args)
#       Only rev-parse and merge-base, which read refs and objects and never
#       the working tree or the index.
#
# Standard input is closed, so a configuration include of /dev/stdin cannot
# read the build tool's input. Neither the system nor the user's global
# configuration is read, so the operator's safe.directory is not either: a
# checkout owned by another user makes git refuse, and the caller builds
# more. This matches the Go build tool (#22197).
#
# Which git
# ---------
#
# resolve_git finds git on PATH itself, only in absolute PATH entries (a
# relative entry, or Windows' implicit current directory, would find a git
# in the directory the build tool runs in, usually the repository root), and
# only as git.exe on Windows (a .bat or .cmd would run through cmd.exe). It
# runs the file with every symlink resolved, and refuses a git inside the
# repository being built: a checked-in or planted "git" would otherwise
# answer questions about its own repository. "The repository" is every
# enclosing work tree, not the root alone (repositories_above): a submodule,
# a nested worktree or a --root subdirectory leaves no part of the outer
# checkout trusted. Three checks, any one refuses:
#
#   1. spellings, case ignored, on whole path components: the program as
#      found and as resolved, against the root as given and as resolved;
#   2. resolved paths: File.realpath follows every symlink;
#   3. identity: the resolved program and each directory above it are
#      compared with the root by File.identical? (device and inode; volume
#      serial and file index on Windows), after a File.stat that must
#      succeed, which sees through case-insensitive file systems, Unicode
#      normalisation and bind mounts.
#
# Every step that cannot answer refuses. With no trustworthy git, every
# command returns a failed Result, exactly as when git is not installed, and
# every caller already builds more. Out of scope, as for Go: a hard link to
# a repository file placed outside it, and a directory on the resolved path
# swapped for a symlink between the check and the start; both need write
# access outside the checkout.

require "open3"

module BuildTool
  module GitExec
    module_function

    # The empty hooks directory. Git for Windows maps this spelling to NUL,
    # so one spelling serves every platform. It is spelled literally, not as
    # File::NULL, so the argument list matches the Go and Python goldens
    # byte for byte on every host.
    NULL_DEVICE = "/dev/null" # standard:disable Style/FileNull

    GLOBAL_ARGS = [
      "--no-pager",
      "--work-tree=.",
      "-c", "core.fsmonitor=false",
      "-c", "core.hooksPath=#{NULL_DEVICE}",
      "-c", "diff.submodule=short",
      "-c", "core.alternateRefsCommand=",
      "-c", "credential.helper=",
      "-c", "core.askPass=",
      "-c", "core.commitGraph=false",
      "-c", "advice.graftFileDeprecated=false"
    ].freeze

    DIFF_ARGS = %w[
      --no-ext-diff --no-textconv --submodule=short --ignore-submodules=none
      --no-color --text --no-relative --inter-hunk-context=0
    ].freeze

    HARDENED_ENV = {
      "GIT_CONFIG_NOSYSTEM" => "1",
      "GIT_CONFIG_GLOBAL" => NULL_DEVICE,
      "GIT_PAGER" => "cat",
      # Untranslated messages and byte-order sorting, so what a caller reads
      # back does not depend on the operator's language (as the Go adapter).
      "LC_ALL" => "C",
      "GIT_NO_LAZY_FETCH" => "1",
      "GIT_ALLOW_PROTOCOL" => "",
      "GIT_TERMINAL_PROMPT" => "0",
      "GIT_OPTIONAL_LOCKS" => "0",
      "GIT_NO_REPLACE_OBJECTS" => "1",
      "GIT_GRAFT_FILE" => NULL_DEVICE,
      "GIT_TEST_COMMIT_GRAPH" => "0"
    }.freeze

    # The only subcommands run_git runs: they read refs and objects, never
    # the working tree or the index.
    OBJECT_ONLY_SUBCOMMANDS = %w[rev-parse merge-base].freeze

    # The only options diff_commits passes on. Anything else could take a
    # separate value (-G x, -O file, --output file) and change how git reads
    # the arguments after it.
    DIFF_OPTIONS = %w[--no-renames --name-only --name-status -z].freeze
    UNIFIED = /\A--unified=[0-9]{1,4}\z/
    OBJECT_ID = /\A(?:[0-9a-f]{40}|[0-9a-f]{64})\z/

    # A finished git command: its output, and whether it succeeded. A command
    # killed by its timeout has timed_out set and ok false, and so does one
    # whose output pipe stayed open after it exited (see capture).
    Result = Data.define(:stdout, :stderr, :ok, :timed_out)

    # git_args -- git's full argument list (without the program name).
    #
    #   git_args("diff", "--name-only", "a", "b", "--")
    #   # => ["--no-pager", "--work-tree=.", "-c", "core.fsmonitor=false", ...,
    #   #     "diff", "--no-ext-diff", ..., "--inter-hunk-context=0",
    #   #     "--name-only", "a", "b", "--"]
    def git_args(subcommand, *args)
      out = GLOBAL_ARGS + [subcommand]
      out.concat(DIFF_ARGS) if subcommand == "diff"
      out.concat(args)
    end

    CEILING = "GIT_CEILING_DIRECTORIES"
    CEILING_SEPARATORS = [":", ";"].freeze
    WINDOWS_KEPT = "SYSTEMROOT"

    # The git to run for one repository: its resolved path and environment.
    HostGit = Data.define(:program, :env)

    def windows?
      Gem.win_platform?
    end

    # git_env -- the whole environment git runs with in repo_root, or nil.
    # Built from nothing: HARDENED_ENV, the ceiling above the resolved root,
    # and on Windows SYSTEMROOT. capture starts git with unsetenv_others, so
    # nothing else is inherited. nil when the root cannot be resolved, is a
    # file-system root, or has a parent holding ":" or ";".
    #
    #   git_env("/work/repo")
    #   # => {"GIT_CONFIG_NOSYSTEM" => "1", ..., "GIT_CEILING_DIRECTORIES" => "/work"}
    def git_env(repo_root)
      root = File.realpath(File.expand_path(repo_root.to_s))
      parent = File.dirname(root)
      return nil if parent == root
      # Git splits GIT_CEILING_DIRECTORIES at ":" (";" on Windows) and drops
      # relative pieces: /work/a:b would read as "/work/a" and "b", no
      # ceiling at all. Refuse both everywhere, after a drive ("C:").
      tail = windows? ? parent.sub(/\A[A-Za-z]:/, "") : parent
      return nil if CEILING_SEPARATORS.any? { |c| tail.include?(c) }
      env = HARDENED_ENV.merge(CEILING => parent)
      kept = ENV[WINDOWS_KEPT]
      env[WINDOWS_KEPT] = kept if windows? && kept && !kept.empty?
      env
    rescue SystemCallError, ArgumentError, IOError
      nil
    end

    # look_path -- git in the absolute entries of path_value (default PATH),
    # or nil. Never the current directory, never a relative entry.
    def look_path(path_value = nil)
      path_value = ENV.fetch("PATH", "") if path_value.nil?
      name = windows? ? "git.exe" : "git"
      path_value.split(File::PATH_SEPARATOR).each do |entry|
        next if entry.empty? || !File.absolute_path?(entry)
        candidate = File.join(entry, name)
        return candidate if File.file?(candidate) && File.executable?(candidate)
      end
      nil
    end

    # inside? -- whether path is directory or under it, by spelling: whole
    # components, case ignored everywhere (refusing a git that only looks
    # inside is the safe mistake).
    #
    #   /work/repo/tools/git   /work/repo   true
    #   /work/Repo/git         /work/repo   true   (case ignored)
    #   /work/repo2/git        /work/repo   false  (a sibling)
    def inside?(path, directory)
      p = path.tr("\\", "/").downcase
      d = directory.tr("\\", "/").downcase.chomp("/")
      p == d || p.start_with?("#{d}/")
    end

    # shares_dir_with? -- whether program, or a directory above it, IS root.
    # File.identical? answers false on an error, so each path is stat'ed
    # first: a failed stat raises, and the caller refuses.
    def shares_dir_with?(program, root)
      File.stat(root)
      current = program
      loop do
        File.stat(current)
        return true if File.identical?(current, root)
        parent = File.dirname(current)
        return false if parent == current
        current = parent
      end
    end

    # repositories_above -- every work tree holding start (absolute),
    # innermost first: each directory with a .git entry (a directory, or the
    # file a submodule or linked worktree has), or start alone when none has
    # one. The repository being built can be nested (a submodule, a worktree
    # inside another checkout, a --root subdirectory), and a build step there
    # can write the outer checkout too. The same walk as the TypeScript
    # tool's repositoriesAbove.
    #
    #   /work/outer/.git, /work/outer/sub/.git   (start /work/outer/sub)
    #     => ["/work/outer/sub", "/work/outer"]
    #   /work/plain                              (no .git above it)
    #     => ["/work/plain"]
    def repositories_above(start)
      found = []
      directory = start
      loop do
        # exist? follows symlinks and answers false on an error, so a
        # dangling .git link marks nothing.
        found << directory if File.exist?(File.join(directory, ".git"))
        parent = File.dirname(directory)
        break if parent == directory
        directory = parent
      end
      found.empty? ? [start] : found
    end

    # MAX_SYMLINK_HOPS bounds walks_outside?, as the kernel bounds a lookup
    # (Linux allows 40).
    MAX_SYMLINK_HOPS = 40

    # walks_outside? -- whether resolving path reads every name from outside
    # the root. The path is resolved as the kernel resolves it, one name and
    # one symlink hop at a time; inside.call(dir) must be false for every
    # directory a name is read from and for the file reached. A symlink is a
    # name read from its directory, so a hop through the repository is seen
    # even when the chain ends outside it:
    #
    #   /x/link -> /work/repo, PATH /x/link/out, /work/repo/out -> /tmp
    #     reads "out" from /work/repo                         -> false
    #   /opt/bin/git -> /work/repo/tools/git -> /tmp/x
    #     reads "git" from /work/repo/tools                   -> false
    #
    # Anything it cannot follow refuses: too many hops or a drive-relative
    # target (C:foo). A failed lstat or readlink raises SystemCallError, and
    # the caller refuses.
    def walks_outside?(path, inside)
      drive = drive_of(path)
      resolved = drive + "/"
      pending = split_path(path[drive.length..])
      hops = 0
      until pending.empty?
        name = pending.shift
        next if name == "."
        if name == ".."
          # resolved holds no symlinks, so its parent is the real one.
          resolved = File.dirname(resolved)
          next
        end
        return false if inside.call(resolved)
        candidate = File.join(resolved, name)
        if File.lstat(candidate).symlink?
          hops += 1
          return false if hops > MAX_SYMLINK_HOPS
          target = File.readlink(candidate)
          target_drive = drive_of(target)
          if !target_drive.empty?
            return false unless target[2] == "/" || target[2] == "\\"
            resolved = target_drive + "/"
            target = target[2..]
          elsif target.start_with?("/") || (windows? && target.start_with?("\\"))
            resolved = drive_of(resolved) + "/"
          end
          pending.unshift(*split_path(target))
        else
          resolved = candidate
        end
      end
      !inside.call(resolved)
    end

    # split_path -- the names in path, split only at this platform's
    # separators (off Windows a backslash is an ordinary character).
    def split_path(path)
      path.split(windows? ? %r{[\\/]} : "/").reject(&:empty?)
    end

    # drive_of -- a Windows drive prefix ("C:"), or "" (always "" off
    # Windows, where "c:x" is an ordinary name).
    def drive_of(path)
      windows? ? (path[/\A[A-Za-z]:/] || "") : ""
    end

    # resolve_git -- the git to run for repo_root, symlinks resolved, or nil.
    #
    #   PATH has /usr/bin/git, repo is /work/repo        => "/usr/bin/git"
    #   PATH has /work/repo/tools (holds git)            => nil
    #   /opt/bin/git is a symlink to /work/repo/git      => nil
    #   repo is /work/repo/sub (a submodule),
    #   PATH has /work/repo/tools (holds git)            => nil
    def resolve_git(repo_root, path_value = nil)
      found = look_path(path_value)
      return nil if found.nil?
      spelled = File.expand_path(found)
      program = File.realpath(spelled)
      # Where the found file lives, its directory's symlinks resolved: a
      # PATH entry that reaches the checkout through an alias outside it,
      # its git a symlink out again, is still a file in the checkout.
      home = File.realpath(File.dirname(spelled))
      given_root = File.expand_path(repo_root.to_s)
      root = File.realpath(given_root)
      # Every enclosing work tree, found from the resolved root (compared by
      # spelling and identity) and from the root as given (spelling only: a
      # PATH entry written through the same alias is inside).
      roots = repositories_above(root)
      spellings = roots + repositories_above(given_root)
      spelled_inside = ->(path) { spellings.any? { |d| inside?(path, d) } }
      same_as_inside = ->(path) { roots.any? { |r| shares_dir_with?(path, r) } }
      return nil if [spelled, program, home].any?(&spelled_inside)
      return nil if same_as_inside.call(program) || same_as_inside.call(home)
      # Every directory the lookup reads a name from, one hop at a time: a
      # chain through the repository that ends outside was still chosen by
      # the repository.
      inside_root = ->(dir) { spelled_inside.call(dir) || same_as_inside.call(dir) }
      return nil unless walks_outside?(spelled, inside_root)
      # A git.exe symlink can resolve to a file of another name; Windows
      # would run a .cmd through cmd.exe.
      return nil if windows? && !program.downcase.end_with?(".exe")
      program
    rescue SystemCallError, ArgumentError, IOError
      nil
    end

    # host_git -- the resolved git and its environment, or nil when there is
    # no trustworthy git for repo_root.
    def host_git(repo_root)
      program = resolve_git(repo_root)
      env = git_env(repo_root)
      (program && env) ? HostGit.new(program: program, env: env) : nil
    end

    NO_GIT = "no trustworthy git for this repository"

    # run_git -- run rev-parse or merge-base, hardened. Any other subcommand
    # raises ArgumentError (diffs use diff_commits).
    def run_git(cwd, subcommand, *args, timeout: nil)
      unless OBJECT_ONLY_SUBCOMMANDS.include?(subcommand)
        raise ArgumentError, "run_git: #{subcommand.inspect} is not allowed; diffs use diff_commits"
      end
      git = host_git(cwd)
      return failure(NO_GIT) if git.nil?
      capture(git, cwd, subcommand, *args, timeout: timeout)
    end

    # diff_commits -- diff two commits, from base (or its merge base with
    # head).
    #
    # merge_base: true is "git diff base...head"; false is "git diff base
    # head". Each side is resolved to a commit id first, so git sees
    # "diff <options> <id> <id> -- <paths>" and nothing else. When a side
    # does not resolve, the result is a failure and no diff runs. Options
    # outside the fixed list raise ArgumentError.
    #
    # A step that times out ends the call at once with timed_out set, so a
    # git that blocks (a FIFO include, say) costs one timeout, not one per
    # step; callers should not retry a timed-out result either.
    def diff_commits(cwd, base, head, *options, paths: [], merge_base: true, timeout: nil)
      options.each do |option|
        next if DIFF_OPTIONS.include?(option) || UNIFIED.match?(option)
        raise ArgumentError, "diff_commits: option #{option.inspect} is not allowed"
      end
      git = host_git(cwd)
      return failure(NO_GIT) if git.nil?
      base_id = resolve_commit(git, cwd, base, timeout)
      return base_id if base_id.is_a?(Result)
      head_id = resolve_commit(git, cwd, head, timeout)
      return head_id if head_id.is_a?(Result)
      if merge_base
        found = capture(git, cwd, "merge-base", base_id, head_id, timeout: timeout)
        return found if found.timed_out
        base_id = found.stdout.strip
        return failure("no merge base") unless found.ok && OBJECT_ID.match?(base_id)
      end
      capture(git, cwd, "diff", *options, base_id, head_id, "--", *paths, timeout: timeout)
    end

    # resolve_commit -- the commit id a revision names, or a failed Result
    # (timed_out set when git did not answer in time).
    #
    # The ^{commit} suffix refuses anything but a commit and, appended to
    # every revision, already keeps one spelled like an option ("-G",
    # "--default=HEAD") from matching an option on git 2.43.
    # --end-of-options is a second layer for gits that parse differently.
    def resolve_commit(git, cwd, revision, timeout)
      result = capture(git, cwd, "rev-parse", "--verify", "--quiet", "--end-of-options",
        "#{revision}^{commit}", timeout: timeout)
      return result if result.timed_out
      oid = result.stdout.strip
      (result.ok && OBJECT_ID.match?(oid)) ? oid : failure("unresolved revision")
    end

    def failure(reason)
      Result.new(stdout: "".b, stderr: reason, ok: false, timed_out: false)
    end

    # capture -- start git with the hardening, close its standard input,
    # read both pipes, and kill it if timeout (seconds) passes. Output is
    # raw bytes (binary encoding): no newline translation, no locale.
    #
    # git is a HostGit: its resolved program runs (the [program, argv0] form
    # never goes through a shell or a PATH search) with exactly its
    # environment (unsetenv_others drops everything inherited).
    def capture(git, cwd, subcommand, *args, timeout:)
      Open3.popen3(git.env, [git.program, git.program], *git_args(subcommand, *args),
        chdir: cwd.to_s, unsetenv_others: true) do |stdin, stdout, stderr, wait|
        stdin.close
        stdout.binmode
        stderr.binmode
        out_reader = quiet_reader(stdout)
        err_reader = quiet_reader(stderr)
        unless wait.join(timeout)
          begin
            Process.kill("KILL", wait.pid)
          rescue Errno::ESRCH
            nil
          end
          wait.join
          # A grandchild could still hold the pipes open; do not wait on it.
          out, = finish(out_reader, stdout)
          err, = finish(err_reader, stderr)
          return Result.new(stdout: out, stderr: err, ok: false, timed_out: true)
        end
        # git has exited, but a process it started (a hook, a helper) can
        # have inherited the pipes and still hold them open, so the reads
        # are bounded here too. Output cut short is not git's answer: an
        # empty diff would read as "nothing changed". So an unfinished read
        # fails closed, as a timeout, which callers do not retry.
        out, out_done = finish(out_reader, stdout)
        err, err_done = finish(err_reader, stderr)
        unless out_done && err_done
          return Result.new(stdout: "".b, stderr: err + "\n".b + PIPE_HELD_OPEN, ok: false, timed_out: true)
        end
        Result.new(stdout: out, stderr: err, ok: wait.value.success?, timed_out: false)
      end
    rescue SystemCallError => e
      # git is not installed, or cwd does not exist.
      Result.new(stdout: "".b, stderr: e.message, ok: false, timed_out: false)
    end

    # quiet_reader -- a thread that reads io to its end. When finish closes a
    # pipe that someone else still holds open, the read ends in IOError, and
    # finish handles that at join. Without report_on_exception = false, Ruby
    # would also print "terminated with exception" on standard error for a
    # failure that is already handled.
    def quiet_reader(io)
      Thread.new do
        Thread.current.report_on_exception = false
        io.read
      end
    end

    # How long a reader may take to reach the end of its pipe once git has
    # exited (or been killed).
    READ_GRACE_SECONDS = 1

    # Added to stderr when a read is cut short after git exited.
    PIPE_HELD_OPEN = "git exited, but its output pipe stayed open; the output was not read to the end".b

    # finish -- what a reader thread got, and whether it read to the end.
    # It waits at most READ_GRACE_SECONDS; then the pipe is closed, which
    # ends the thread's read with IOError, and the answer is ["", false].
    # A reader that failed on its own is also unfinished.
    #
    #   reader done in time   => [its bytes, true]
    #   pipe still held open  => ["", false]   (pipe closed, thread ended)
    def finish(reader, io)
      return [reader.value, true] if reader.join(READ_GRACE_SECONDS)
      io.close
      reader.join
      ["".b, false]
    rescue IOError
      ["".b, false]
    end
  end
end
