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
# The environment is the inherited one, overridden by:
#
#   GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
#   GIT_ALLOW_PROTOCOL=        (empty) no transport at all, on every git
#   GIT_TERMINAL_PROMPT=0      never wait for a password
#   GIT_OPTIONAL_LOCKS=0       do not write the index while reading
#   GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
#   GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
#                              which would move the merge base forward and
#                              hide committed changes from the change list
#   GIT_TEST_COMMIT_GRAPH=0    an inherited truthy value would turn the
#                              commit-graph back on over core.commitGraph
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
# read the build tool's input. The user's own system and global
# configuration are still read: they belong to whoever runs the build tool
# (for example safe.directory), not to the repository being built.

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
    # killed by its timeout has timed_out set and ok false.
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

    # git_env -- the environment overrides Open3 merges over the inherited
    # environment. Open3 applies these after the parent's variables, so they
    # win over anything inherited.
    def git_env
      HARDENED_ENV.dup
    end

    # run_git -- run rev-parse or merge-base, hardened. Any other subcommand
    # raises ArgumentError (diffs use diff_commits).
    def run_git(cwd, subcommand, *args, timeout: nil)
      unless OBJECT_ONLY_SUBCOMMANDS.include?(subcommand)
        raise ArgumentError, "run_git: #{subcommand.inspect} is not allowed; diffs use diff_commits"
      end
      capture(cwd, subcommand, *args, timeout: timeout)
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
      base_id = resolve_commit(cwd, base, timeout)
      return base_id if base_id.is_a?(Result)
      head_id = resolve_commit(cwd, head, timeout)
      return head_id if head_id.is_a?(Result)
      if merge_base
        found = run_git(cwd, "merge-base", base_id, head_id, timeout: timeout)
        return found if found.timed_out
        base_id = found.stdout.strip
        return failure("no merge base") unless found.ok && OBJECT_ID.match?(base_id)
      end
      capture(cwd, "diff", *options, base_id, head_id, "--", *paths, timeout: timeout)
    end

    # resolve_commit -- the commit id a revision names, or a failed Result
    # (timed_out set when git did not answer in time).
    #
    # The ^{commit} suffix refuses anything but a commit and, appended to
    # every revision, already keeps one spelled like an option ("-G",
    # "--default=HEAD") from matching an option on git 2.43.
    # --end-of-options is a second layer for gits that parse differently.
    def resolve_commit(cwd, revision, timeout)
      result = run_git(cwd, "rev-parse", "--verify", "--quiet", "--end-of-options",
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
    def capture(cwd, subcommand, *args, timeout:)
      Open3.popen3(git_env, "git", *git_args(subcommand, *args), chdir: cwd.to_s) do |stdin, stdout, stderr, wait|
        stdin.close
        stdout.binmode
        stderr.binmode
        out_reader = Thread.new { stdout.read }
        err_reader = Thread.new { stderr.read }
        unless wait.join(timeout)
          begin
            Process.kill("KILL", wait.pid)
          rescue Errno::ESRCH
            nil
          end
          wait.join
          # A grandchild could still hold the pipes open; do not wait on it.
          out = drain(out_reader, stdout)
          err = drain(err_reader, stderr)
          return Result.new(stdout: out, stderr: err, ok: false, timed_out: true)
        end
        Result.new(stdout: out_reader.value, stderr: err_reader.value, ok: wait.value.success?, timed_out: false)
      end
    rescue SystemCallError => e
      # git is not installed, or cwd does not exist.
      Result.new(stdout: "".b, stderr: e.message, ok: false, timed_out: false)
    end

    # drain -- what a reader thread got, waiting at most one second; then
    # the pipe is closed, which ends the thread's read with IOError.
    def drain(reader, io)
      return reader.value if reader.join(1)
      io.close
      reader.join
      "".b
    rescue IOError
      "".b
    end
  end
end
