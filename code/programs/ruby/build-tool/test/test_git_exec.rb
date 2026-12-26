# frozen_string_literal: true

# test_git_exec.rb -- the hardened door to git
# =============================================
#
# Issue #21847: the build tool's git commands must not run programs, fetch,
# read the working tree, or answer "nothing changed" because of the
# repository's own .git/config. Each trap below is planted in a real
# repository and points at a script that leaves a marker file. A plain git
# command is the *negative control*: it must trip the trap (or show the
# hiding effect), proving the trap is live. Then the build tool's own entry
# points run, and must not.
#
# Sections:
#
#   1. Arguments and environment -- the exact hardening.
#   2. Ratchet -- no source file but git_exec.rb and executor.rb starts a
#      program.
#   3. Planted programs -- diff.external, textconv, fsmonitor, clean filters.
#   4. No fetch -- a planted upload-pack, and an https remote pointed at a
#      local listener with a cookie file aimed at a victim.
#   5. Submodules -- diff.submodule=diff would start an unhardened child.
#   6. Fail closed -- an unreadable or hidden ci.yml patch means a full
#      rebuild, and the CLI honours it.

require_relative "test_helper"
require_relative "../lib/build_tool/git_exec"
require "open3"
require "ripper"
require "socket"
require "rbconfig"

class TestGitExec < Minitest::Test
  GitExec = BuildTool::GitExec
  CIWorkflow = BuildTool::CIWorkflow
  CI = BuildTool::CIWorkflow::CI_WORKFLOW_PATH
  LIB = Pathname(__dir__).parent / "lib" / "build_tool"
  TOOL_DIR = Pathname(__dir__).parent
  # Git's reasons for refusing a lazy fetch: the first from GIT_NO_LAZY_FETCH
  # (gits 2.44 to 2.55 print it), the second from the empty
  # GIT_ALLOW_PROTOCOL. Newer gits refuse under GIT_NO_LAZY_FETCH without a
  # word and report only the missing object, so a test proving *why* git
  # failed also accepts stderr naming the object it dropped
  # (failed_on_missing?).
  FETCH_REFUSED = ["lazy fetching disabled", "not allowed"].freeze

  GLOBAL = [
    "--no-pager", "--work-tree=.",
    "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
    "-c", "diff.submodule=short", "-c", "core.alternateRefsCommand=",
    "-c", "credential.helper=", "-c", "core.askPass=",
    "-c", "core.commitGraph=false", "-c", "advice.graftFileDeprecated=false"
  ].freeze

  # -- 1. Arguments and environment ------------------------------------------

  def test_git_args_diff_gets_diff_hardening
    assert_equal GLOBAL + %w[diff --no-ext-diff --no-textconv --submodule=short
      --ignore-submodules=none --no-color --text --no-relative --inter-hunk-context=0
      --name-only a b --],
      GitExec.git_args("diff", "--name-only", "a", "b", "--")
  end

  def test_git_args_other_subcommands_get_global_hardening_only
    assert_equal GLOBAL + %w[rev-parse HEAD], GitExec.git_args("rev-parse", "HEAD")
  end

  def test_git_env_is_built_from_nothing
    # Issue #22382: the whole environment, nothing inherited.
    with_env("GIT_ALLOW_PROTOCOL" => "file:https:ext", "GIT_NO_LAZY_FETCH" => "0",
      "GIT_DIR" => "/elsewhere", "GIT_INDEX_FILE" => "/elsewhere/index") do
      Dir.mktmpdir do |dir|
        repo = File.join(dir, "repo")
        Dir.mkdir(repo)
        expected = {
          "GIT_CONFIG_NOSYSTEM" => "1", "GIT_CONFIG_GLOBAL" => "/dev/null", "GIT_PAGER" => "cat",
          "LC_ALL" => "C",
          "GIT_NO_LAZY_FETCH" => "1", "GIT_ALLOW_PROTOCOL" => "", "GIT_TERMINAL_PROMPT" => "0",
          "GIT_OPTIONAL_LOCKS" => "0", "GIT_NO_REPLACE_OBJECTS" => "1",
          "GIT_GRAFT_FILE" => "/dev/null", "GIT_TEST_COMMIT_GRAPH" => "0",
          "GIT_CEILING_DIRECTORIES" => File.realpath(dir)
        }
        expected["SYSTEMROOT"] = ENV["SYSTEMROOT"] if Gem.win_platform? && ENV["SYSTEMROOT"]
        assert_equal expected, GitExec.git_env(repo)
      end
    end
  end

  def test_git_env_refuses_what_has_no_ceiling
    Dir.mktmpdir do |dir|
      assert_nil GitExec.git_env(File.join(dir, "missing"))
      assert_nil GitExec.git_env(File.expand_path("/"))
      # Git splits GIT_CEILING_DIRECTORIES at ":" and ";", so such a parent
      # would stop being a ceiling.
      %w[a:b a;b].each do |name|
        root = File.join(dir, name, "repo")
        begin
          FileUtils.mkdir_p(root)
        rescue SystemCallError
          next # not a legal file name here (Windows ":")
        end
        assert_nil GitExec.git_env(root), name
      end
      plain = File.join(dir, "plain", "repo")
      FileUtils.mkdir_p(plain)
      refute_nil GitExec.git_env(plain)
    end
  end

  # stub_singleton -- replace obj.name for the block with a value, or with
  # a callable's answer, then restore the original. (Minitest 6 dropped
  # minitest/mock; this is the one piece of it these tests need.)
  def stub_singleton(obj, name, value)
    original = obj.method(name)
    replacement = value.respond_to?(:call) ? value : ->(*_args, **_opts) { value }
    obj.define_singleton_method(name) { |*args, **opts, &block| replacement.call(*args, **opts, &block) }
    yield
  ensure
    obj.define_singleton_method(name, original)
  end

  # with_env -- set variables for the block, then restore every one.
  def with_env(vars)
    saved = vars.keys.to_h { |k| [k, ENV[k]] }
    vars.each { |k, v| ENV[k] = v }
    yield
  ensure
    saved.each { |k, v| v.nil? ? ENV.delete(k) : ENV[k] = v }
  end

  def test_git_closes_standard_input
    # A config include of /dev/stdin would read the build tool's input; git
    # must get an already-closed pipe. Feed the parent a pipe that never
    # closes: if git inherited it, a stdin include would block until the
    # timeout.
    Dir.mktmpdir do |dir|
      run_plain(dir, "init", "-q")
      run_plain(dir, "config", "include.path", "/dev/stdin")
      reader, writer = IO.pipe
      saved = $stdin.dup
      $stdin.reopen(reader)
      result = GitExec.run_git(dir, "rev-parse", "--git-dir", timeout: 5)
      refute result.timed_out, "git read the build tool's standard input"
    ensure
      $stdin.reopen(saved) if saved
      writer&.close
      reader&.close
    end
  end

  # -- 2. Ratchet ----------------------------------------------------------------

  LAUNCHERS = %w[git_exec.rb executor.rb].freeze
  LAUNCH_IDENTS = %w[system spawn exec popen popen2 popen2e popen3 capture2 capture2e
    capture3 pipeline pipeline_r pipeline_w pipeline_rw pipeline_start fork syscall].freeze
  # Methods that call another method by a computed name, or run code.
  DYNAMIC_IDENTS = %w[eval instance_eval class_eval module_eval instance_exec
    send public_send __send__ method public_method instance_method
    const_get].freeze
  LAUNCH_CONSTS = %w[Open3 PTY Fiddle].freeze
  # IO class methods that start a program when the path begins with "|".
  IO_PIPE_READERS = %w[read readlines foreach write binread binwrite].freeze

  # launch_sites -- line numbers where Ruby source could start a program:
  #
  #   `...`, %x(...), <<~`CMD`      a shell command
  #   system, spawn, exec, popen*,  a launching method, called or named by
  #   capture*, pipeline*, fork,    symbol
  #   syscall
  #   Open3, PTY, Fiddle            a launching library
  #   send, method, const_get,      a method or constant reached by a
  #   eval and friends              computed name
  #   open(...), Kernel.open        Kernel#open starts "|cmd"
  #   IO.read("|cmd") and friends   the same pipe form on IO
  #   "git", %w[git ...]            git named as a whole word
  #
  # File.open and File.read are not hits: File never opens a pipe. Ripper's
  # tokens keep comments and string contents apart, so a word in a comment
  # or a message is not a hit.
  def launch_sites(source)
    found = []
    tokens = Ripper.lex(source)
    kind = ->(i) { (i >= 0) ? tokens[i]&.dig(1) : nil }
    text_at = ->(i) { (i >= 0) ? tokens[i]&.dig(2) : nil }
    tokens.each_with_index do |((line, _col), type, text, _state), i|
      case type
      when :on_backtick
        found << line
      when :on_heredoc_beg
        found << line if text.include?("`")
      when :on_ident
        dotted = kind.call(i - 1) == :on_period
        receiver = dotted ? text_at.call(i - 2) : nil
        found << line if LAUNCH_IDENTS.include?(text) || DYNAMIC_IDENTS.include?(text)
        found << line if text == "open" && (!dotted || %w[Kernel IO URI].include?(receiver))
        found << line if receiver == "IO" && IO_PIPE_READERS.include?(text)
      when :on_const
        found << line if LAUNCH_CONSTS.include?(text)
      when :on_tstring_content
        prev = kind.call(i - 1)
        nxt = kind.call(i + 1)
        whole = prev == :on_tstring_beg && nxt == :on_tstring_end
        word = %i[on_qwords_beg on_words_beg on_words_sep].include?(prev) &&
          %i[on_words_sep on_tstring_end].include?(nxt)
        found << line if text == "git" && (whole || word)
      end
    end
    found.uniq.sort
  end

  def test_ratchet_detects_planted_launches
    {
      'system("git", "diff")' => [1],
      "x = `git diff`" => [1],
      "x = %x(git diff)" => [1],
      "Open3.capture3(cmd)" => [1],
      'IO.popen(["git"])' => [1],
      'Process.spawn("x")' => [1],
      "Kernel.send(:system, cmd)" => [1],
      'Kernel.send("sys" + "tem", cmd)' => [1],
      "Kernel.public_send(name, cmd)" => [1],
      "Kernel.__send__(name, cmd)" => [1],
      "Kernel.method(name).call(cmd)" => [1],
      'Object.const_get("Op" + "en3")' => [1],
      "Fiddle::Function.new(sym, [], 0)" => [1],
      "eval(code)" => [1],
      'open("|git diff")' => [1],
      'Kernel.open("|" + cmd)' => [1],
      'IO.read("|git diff")' => [1],
      "IO.readlines(cmd)" => [1],
      "IO.foreach(cmd) { }" => [1],
      "IO.write(cmd, x)" => [1],
      "x = <<~`CMD`\n  git diff\nCMD\n" => [1],
      'cmd = ["git", "diff"]' => [1],
      "cmd = %w[git diff]" => [1],
      "cmd = %W[--no-pager git]" => [1],
      'File.open("x") { }' => [],
      'File.read("x")' => [],
      "x = <<~TEXT\n  git diff\nTEXT\n" => [],
      "words = %w[gitk github]" => [],
      "# system call in a comment\nx = 1" => [],
      'puts "run git diff"' => [],
      'File.join("a", "b")' => []
    }.each do |source, lines|
      assert_equal lines, launch_sites(source), source
    end
  end

  def test_only_git_exec_and_executor_start_programs
    files = Dir[LIB.join("**", "*.rb").to_s] + Dir[TOOL_DIR.join("tools", "*.rb").to_s] +
      [TOOL_DIR.join("build.rb").to_s]
    assert_operator files.size, :>, 10
    offenders = files.flat_map do |path|
      next [] if File.dirname(path) == LIB.to_s && LAUNCHERS.include?(File.basename(path))
      launch_sites(File.read(path)).map { |line| "#{File.basename(path)}:#{line}" }
    end
    assert_empty offenders, "start git through BuildTool::GitExec"
  end

  # -- Hostile repository fixture ------------------------------------------

  # Variables that redirect what git reads: its grafts file, its replace
  # refs, its repository, object store, index or work tree. The fixtures and
  # negative controls run git without them. One inherited from the test
  # process (GIT_GRAFT_FILE=/dev/null, say) would disarm a forgery, so the
  # unprotected command looks as safe as the hardened one and the test proves
  # nothing (#22526). A nil value in an environment hash unsets the variable;
  # a test that wants one passes it explicitly.
  GIT_REDIRECTS = %w[GIT_GRAFT_FILE GIT_NO_REPLACE_OBJECTS GIT_REPLACE_REF_BASE
    GIT_DIR GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES
    GIT_INDEX_FILE GIT_WORK_TREE GIT_SHALLOW_FILE].freeze
  PROBE_ENV = GIT_REDIRECTS.to_h { |name| [name, nil] }
    .merge("GIT_CONFIG_NOSYSTEM" => "1", "GIT_CONFIG_GLOBAL" => File::NULL).freeze
  # Set to 1 to run the grafts test on a git that cannot apply
  # .git/info/grafts. Without it, a graft that does not take is a failure.
  WITHOUT_GRAFTS = "BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS"

  # A two-commit repository, a trap script that leaves a marker, and an
  # environment that ignores the runner's own git configuration.
  class Hostile
    attr_reader :root, :dir, :marker, :trap, :env

    def initialize(root)
      @root = Pathname(root)
      @dir = @root / "repo"
      @marker = @root / "trap-fired"
      @trap = @root / "trap.sh"
      @env = PROBE_ENV.dup
      %w[HTTPS_PROXY https_proxy HTTP_PROXY http_proxy ALL_PROXY all_proxy].each { |k| @env[k] = nil }
      @trap.write("#!/bin/sh\ntouch '#{@marker}'\ncat \"$1\" 2>/dev/null\nexit 0\n")
      @trap.chmod(0o755)
      @dir.mkpath
      git("init", "-q", "-b", "main")
      write("code/packages/ruby/demo/BUILD", "bundle exec rake test\n")
      write("code/packages/ruby/demo/ci.txt", "one\n")
      git("add", "-A")
      git("commit", "-qm", "base")
      git("branch", "base")
      write("code/packages/ruby/demo/BUILD", "bundle exec rake test\nstandardrb\n")
      write("code/packages/ruby/demo/ci.txt", "two\n")
      git("add", "-A")
      git("commit", "-qm", "change")
    end

    def git(*args, chdir: @dir)
      out, err, status = Open3.capture3(@env, "git", "-c", "user.name=t",
        "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", *args, chdir: chdir.to_s)
      raise "git #{args.inspect}: #{err}" unless status.success?
      out.strip
    end

    # The negative control: an unhardened git.
    def plain(*args, extra_env: {})
      out, _err, status = Open3.capture3(@env.merge(extra_env), "git", *args, chdir: @dir.to_s)
      [out, status]
    end

    def write(rel, body)
      path = @dir / rel
      path.dirname.mkpath
      path.write(body)
    end

    def tripped?
      return false unless @marker.exist?
      @marker.delete
      true
    end

    def drop_object(oid)
      (@dir / ".git" / "objects" / oid[0, 2] / oid[2..]).delete
    end

    def claim_partial_clone(url)
      git("config", "core.repositoryformatversion", "1")
      git("config", "extensions.partialClone", "origin")
      git("config", "remote.origin.promisor", "true")
      git("config", "remote.origin.url", url)
    end

    # Make ci.yml's last commit a shared (non-toolchain) edit.
    def ci_edit!
      write(CI, "jobs:\n  build:\n    runs-on: ubuntu-latest\n")
      git("add", "-A")
      git("commit", "-qm", "ci")
      git("branch", "-f", "base")
      write(CI, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n")
      git("add", "-A")
      git("commit", "-qm", "ci change")
      self
    end
  end

  def hostile
    skip "the planted traps are POSIX shell scripts" if Gem.win_platform?
    skip "git is not installed" unless system("git", "--version", out: File::NULL)
    Dir.mktmpdir do |root|
      yield Hostile.new(root)
    end
  end

  def run_plain(dir, *args)
    assert system(PROBE_ENV, "git", *args, chdir: dir.to_s, out: File::NULL, err: File::NULL),
      "git #{args.first}"
  end

  def all_toolchains
    CIWorkflow::ALL_TOOLCHAINS.to_set
  end

  # -- 3. Planted programs -------------------------------------------------

  def test_patch_diff_runs_no_external_diff_or_textconv
    hostile do |h|
      %w[diff.external diff.trap.textconv].each do |key|
        h.git("config", key, h.trap.to_s)
        h.write(".git/info/attributes", "* diff=trap\n")
        h.plain("diff", "--unified=0", "base...HEAD", "--", "code/packages/ruby/demo/ci.txt")
        assert h.tripped?, "negative control: #{key} did not fire"
        patch = CIWorkflow.file_diff(h.dir, "base", "code/packages/ruby/demo/ci.txt")
        assert_includes patch, "+two"
        refute h.tripped?, "the build tool's patch diff ran #{key}"
        h.git("config", "--unset", key)
      end
    end
  end

  def test_change_list_runs_no_fsmonitor
    hostile do |h|
      h.git("config", "core.fsmonitor", h.trap.to_s)
      h.plain("diff", "--name-only")
      assert h.tripped?, "negative control: core.fsmonitor did not fire"
      # run_git refuses a working-tree diff outright, so check the -c layer
      # by itself with the same arguments and environment.
      _out, _err, status = Open3.capture3(GitExec.git_env(h.dir), GitExec.resolve_git(h.dir),
        *GitExec.git_args("diff", "--name-only"), chdir: h.dir.to_s, stdin_data: "",
        unsetenv_others: true)
      assert status.success?
      refute h.tripped?, "the hardened arguments ran core.fsmonitor"
      assert_equal %w[code/packages/ruby/demo/BUILD code/packages/ruby/demo/ci.txt],
        BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base")
      refute h.tripped?
    end
  end

  def test_no_diff_reads_the_working_tree
    hostile do |h|
      h.git("commit", "--allow-empty", "-qm", "fix..thing")
      h.git("config", "filter.t.clean", h.trap.to_s)
      h.write(".git/info/attributes", "* filter=t\n")
      stale = h.dir / "code/packages/ruby/demo/ci.txt"
      make_stale = -> { File.utime(1, 1, stale.to_s) }
      make_stale.call
      h.plain("diff", "--name-only")
      assert h.tripped?, "negative control: filter.t.clean did not run"
      [%w[-G x HEAD --], %w[:/fix..thing --]].each do |shape|
        make_stale.call
        h.plain("diff", "--name-only", *shape)
        assert h.tripped?, "negative control: #{shape} did not reach the work tree"
      end
      %w[diff status ls-files add checkout fetch].each do |subcommand|
        assert_raises(ArgumentError) { GitExec.run_git(h.dir, subcommand) }
      end
      %w[-G -O -S -l --output --cached --no-index x].each do |option|
        assert_raises(ArgumentError) { GitExec.diff_commits(h.dir, "base", "HEAD", option) }
      end
      ["base", ":/fix..thing", "HEAD^{/fix..thing}", "-G", "--cached", "x..y",
        "--default=HEAD", "--all"].each do |base|
        [true, false].each do |merge_base|
          make_stale.call
          GitExec.diff_commits(h.dir, base, "HEAD", "--name-only", merge_base: merge_base)
          refute h.tripped?, "diff_commits(#{base.inspect}) ran the clean filter"
        end
      end
      ["-G", "--default=HEAD", "--all"].each do |option_like|
        refute GitExec.diff_commits(h.dir, option_like, "HEAD", "--name-only").ok
      end
      result = GitExec.diff_commits(h.dir, "base", "HEAD", "--name-only")
      assert result.ok
      assert_includes result.stdout, "ci.txt"
    end
  end

  # -- 4. No fetch -----------------------------------------------------------

  # Whether git failed on the dropped object: a stated refusal, or its id.
  def failed_on_missing?(stderr, dropped)
    FETCH_REFUSED.any? { |r| stderr.include?(r) } || stderr.include?(dropped)
  end

  # Makes h a partial clone whose upload-pack is the trap, drops one tree,
  # and returns that tree's id.
  def partial_clone_with_trapped_upload_pack(h)
    tree = h.git("rev-parse", "HEAD:code/packages/ruby/demo")
    h.claim_partial_clone(h.dir.to_s)
    h.git("config", "remote.origin.uploadpack", h.trap.to_s)
    h.git("config", "protocol.file.allow", "always")
    h.drop_object(tree)
    h.plain("diff", "--name-only", "base...HEAD", "--")
    assert h.tripped?, "negative control: a plain diff did not lazy-fetch"
    tree
  end

  def test_no_lazy_fetch_runs_upload_pack
    hostile do |h|
      tree = partial_clone_with_trapped_upload_pack(h)
      assert_nil BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base")
      refute h.tripped?, "the build tool's git lazy-fetched, running upload-pack"
      result = GitExec.diff_commits(h.dir, "base", "HEAD", "--name-only")
      refute result.ok
      assert failed_on_missing?(result.stderr, tree), result.stderr
      refute h.tripped?
    end
  end

  def test_each_fetch_layer_holds_on_its_own
    hostile do |h|
      tree = partial_clone_with_trapped_upload_pack(h)
      diff = lambda do |overrides|
        _out, err, status = Open3.capture3(GitExec.git_env(h.dir).merge(overrides),
          GitExec.resolve_git(h.dir), *GitExec.git_args("diff", "--name-only", "base", "HEAD", "--"),
          chdir: h.dir.to_s, unsetenv_others: true)
        [err, status, h.tripped?]
      end
      # Control: with both layers off, the rest of the hardening does not stop
      # the fetch. So a refusal below is that one layer's own.
      _err, _status, tripped = diff.call("GIT_NO_LAZY_FETCH" => "0", "GIT_ALLOW_PROTOCOL" => "file")
      assert tripped, "control: the hardened git with both layers off did not fetch"
      {"GIT_NO_LAZY_FETCH" => ["GIT_ALLOW_PROTOCOL", "file", "lazy fetching disabled"],
       "GIT_ALLOW_PROTOCOL" => ["GIT_NO_LAZY_FETCH", "0", "not allowed"]}.each do |kept, (dropped, value, reason)|
        err, status, tripped = diff.call(dropped => value)
        # A git without GIT_NO_LAZY_FETCH (before 2.44, unless backported)
        # fetches: only the protocol layer protects it, which the next pass
        # checks. Say so rather than pass quietly.
        if kept == "GIT_NO_LAZY_FETCH" && tripped && !err.include?(reason)
          warn "this git ignores GIT_NO_LAZY_FETCH"
          next
        end
        refute status.success?, "#{kept} alone: git succeeded"
        refute tripped, "#{kept} alone did not stop upload-pack"
        # Gits from 2.56 refuse under GIT_NO_LAZY_FETCH without a word and
        # name only the missing object.
        assert err.include?(reason) || (kept == "GIT_NO_LAZY_FETCH" && err.include?(tree)),
          "#{kept} alone failed for another reason: #{err}"
      end
    end
  end

  def test_no_https_request
    hostile do |h|
      server = TCPServer.new("127.0.0.1", 0)
      connections = Queue.new
      acceptor = Thread.new do
        loop do
          client = server.accept
          connections << 1
          client.close
        end
      rescue IOError
        nil
      end
      victim = h.root / "victim"
      victim.write("victim-original")
      blob = h.git("rev-parse", "base:code/packages/ruby/demo/ci.txt")
      h.claim_partial_clone("https://127.0.0.1:#{server.addr[1]}/repo")
      h.git("config", "http.cookieFile", victim.to_s)
      h.git("config", "http.saveCookies", "true")
      h.git("config", "http.sslVerify", "false")
      h.drop_object(blob)
      h.plain("diff", "--unified=0", "base...HEAD", "--", "code/packages/ruby/demo/ci.txt",
        extra_env: {"GIT_ALLOW_PROTOCOL" => "https", "GIT_TERMINAL_PROMPT" => "0"})
      sleep 0.3
      refute connections.empty?, "negative control: a plain diff did not try to fetch over https"
      connections.clear
      saved = %w[HTTPS_PROXY https_proxy HTTP_PROXY http_proxy ALL_PROXY all_proxy].to_h { |k| [k, ENV.delete(k)] }
      begin
        assert_nil CIWorkflow.file_diff(h.dir, "base", "code/packages/ruby/demo/ci.txt")
      ensure
        saved.each { |k, v| ENV[k] = v if v }
      end
      sleep 0.3
      assert connections.empty?, "the build tool's git made an https connection"
      assert_equal "victim-original", victim.read
    ensure
      server&.close
      acceptor&.join
    end
  end

  # -- 5. Submodules -----------------------------------------------------------

  def test_submodule_diff_starts_no_unhardened_child
    hostile do |h|
      sub = h.root / "sub"
      sub.mkpath
      h.git("init", "-q", "-b", "main", chdir: sub)
      (sub / "f.txt").write("a\n")
      h.git("add", "-A", chdir: sub)
      h.git("commit", "-qm", "a", chdir: sub)
      h.git("-c", "protocol.file.allow=always", "submodule", "add", "-q", sub.to_s, "vendored")
      h.git("commit", "-qm", "add submodule")
      h.git("branch", "-f", "base")
      (h.dir / "vendored" / "f.txt").write("b\n")
      h.git("commit", "-qam", "change inside", chdir: h.dir / "vendored")
      h.git("commit", "-qam", "bump submodule")
      h.git("config", "diff.submodule", "diff")
      h.git("config", "diff.external", h.trap.to_s, chdir: h.dir / "vendored")
      h.plain("diff", "--no-ext-diff", "base...HEAD", "--", "vendored")
      assert h.tripped?, "negative control: the submodule child diff did not run diff.external"
      refute_nil CIWorkflow.file_diff(h.dir, "base", "vendored")
      refute h.tripped?, "the build tool's diff started an unhardened submodule child diff"
    end
  end

  # -- 6. Fail closed --------------------------------------------------------

  def test_unreadable_ci_workflow_patch_forces_a_full_rebuild
    Dir.mktmpdir do |not_a_repo|
      assert_nil CIWorkflow.file_diff(not_a_repo, "base", CI)
      change = CIWorkflow.analyze_changes(not_a_repo, "base")
      assert change.requires_full_rebuild
      assert_equal all_toolchains, change.toolchains
    end
  end

  def test_shared_ci_edit_needs_a_full_rebuild_in_a_clean_repo
    hostile do |h|
      h.ci_edit!
      assert CIWorkflow.analyze_changes(h.dir, "base").requires_full_rebuild
    end
  end

  def test_color_config_cannot_hide_ci_workflow_lines
    hostile do |h|
      h.ci_edit!
      %w[color.diff color.ui].each do |key|
        h.git("config", key, "always")
        out, = h.plain("diff", "--unified=0", "base...HEAD", "--", CI)
        assert_includes out, "\e[", "negative control: #{key} did not color"
        assert_read_ci_edit(h, key)
        h.git("config", "--unset", key)
      end
    end
  end

  def test_inter_hunk_context_cannot_fuse_ci_workflow_hunks
    # diff.interHunkContext fuses nearby hunks even under --unified=0, and
    # the unchanged lines between them become context. A setup-python bump
    # and a shared "run:" edit two lines below then read as one python-only
    # hunk, and ci.yml no longer forces a full rebuild.
    hostile do |h|
      h.ci_edit!
      steps = "jobs:\n  a:\n    steps:\n" \
        "      - uses: actions/setup-python@%s\n" \
        "        name: x\n" \
        "        run: %s\n"
      h.write(CI, format(steps, "v5", "echo hi"))
      h.git("commit", "-qam", "ci base")
      h.git("branch", "-f", "base")
      h.write(CI, format(steps, "v6", "./evil.sh"))
      h.git("commit", "-qam", "ci edit")
      assert CIWorkflow.analyze_changes(h.dir, "base").requires_full_rebuild
      h.git("config", "diff.interHunkContext", "5")
      fused, = h.plain("diff", "--unified=0", "base...HEAD", "--", CI)
      assert_equal 1, fused.scan("\n@@ ").size, "negative control: no fusion\n#{fused}"
      refute CIWorkflow.analyze_patch(fused).requires_full_rebuild, "negative control"
      patch = CIWorkflow.file_diff(h.dir, "base", CI)
      refute_nil patch
      assert_equal 2, patch.scan("\n@@ ").size, patch
      assert CIWorkflow.analyze_changes(h.dir, "base").requires_full_rebuild
    end
  end

  # The history both forgery tests start from. .git/info/grafts and
  # refs/replace each rewrite a commit's parents for rev-parse, merge-base
  # and diff alike. Moving the branch's first commit X under the base moves
  # the merge base forward, and the three-dot diff drops X's changes (ci.yml
  # included) while exiting 0.
  #
  #     honest:   P <- base <- X <- HEAD      forged:   P <- X <- base
  #                                                     P <- X <- HEAD
  #
  # X also gets base's own parent P, so the forged history stays a DAG. With
  # "base X" alone, base and X were each other's ancestors and git's
  # date-ordered merge-base walk answered by which second each commit landed
  # in (#22524).
  Forgery = Data.define(:h, :other, :base, :p, :x) do
    # Whether a plain git now sees X as base's parent. It reads stdout only
    # (a git that honours grafts also prints a hint on stderr), and h.git
    # raises if git cannot answer at all.
    def took?
      h.git("rev-list", "--parents", "-n", "1", "base") == "#{base} #{x}"
    end
  end

  def forgery(h)
    h.ci_edit!
    other = "code/packages/ruby/other/x.txt"
    h.write(other, "x\n")
    h.git("add", "-A")
    h.git("commit", "-qm", "second package")
    base, p, x = ["base", "base~1", "HEAD~1"].map { |rev| h.git("rev-parse", rev) }
    # The forgery means nothing unless it names three distinct commits.
    [base, p, x].each { |id| assert_match(/\A\h{40}\z/, id, "malformed forgery") }
    assert_equal 3, [base, p, x].uniq.size, "malformed forgery"
    Forgery.new(h:, other:, base:, p:, x:)
  end

  # The negative control: a plain git's diff drops everything X changed.
  def assert_plain_git_is_fooled(f)
    out, status = f.h.plain("diff", "--name-only", "base...HEAD", "--")
    assert status.success?, "negative control"
    assert_equal "#{f.other}\n", out, "negative control"
  end

  # The build tool's own entry points still see what X and HEAD changed.
  # It runs without GIT_REDIRECTS, like the negative controls: an inherited
  # one must not do the hardened environment's job for it.
  def assert_build_tool_sees_both_commits(f)
    with_env(GIT_REDIRECTS.to_h { |name| [name, nil] }) do
      assert_equal [CI, f.other], BuildTool::GitDiff.get_changed_files(f.h.dir.to_s, "base")
      assert CIWorkflow.analyze_changes(f.h.dir, "base").requires_full_rebuild
    end
  end

  def test_grafts_cannot_hide_committed_changes
    # GIT_GRAFT_FILE=/dev/null is the build tool's defence.
    hostile do |h|
      f = forgery(h)
      graft = "#{f.base} #{f.x}\n#{f.x} #{f.p}\n"
      h.write(".git/info/grafts", graft)
      assert_equal graft, (h.dir / ".git/info/grafts").read
      # Grafts are deprecated and a git may be built without them. Decide
      # from what this git did, never from its version, whether there is an
      # attack to show, and fail if there is none unless the runner expects
      # that.
      took = f.took?
      assert took || ENV[WITHOUT_GRAFTS] == "1",
        "git did not apply .git/info/grafts, so this test cannot show the attack; " \
        "set #{WITHOUT_GRAFTS}=1 only for a git without grafts support"
      assert_plain_git_is_fooled(f) if took
      assert_build_tool_sees_both_commits(f)
      skip "this git cannot apply .git/info/grafts: no attack could be shown" unless took
    end
  end

  def test_replace_refs_cannot_hide_committed_changes
    # The same forgery through refs/replace, which every supported git
    # honours, so this negative control is never optional.
    # GIT_NO_REPLACE_OBJECTS=1 is the build tool's defence.
    hostile do |h|
      f = forgery(h)
      h.git("replace", "--graft", f.x, f.p)
      h.git("replace", "--graft", f.base, f.x)
      assert f.took?, "git replace --graft did not take"
      assert_plain_git_is_fooled(f)
      assert_build_tool_sees_both_commits(f)
    end
  end

  # Record new_tree as the root tree of the commit whose tree is old_tree.
  # Git takes a commit's tree from .git/objects/info/commit-graph instead of
  # reading the commit object, and does not check the file's trailing
  # checksum when it loads it, so swapping the 20 bytes is enough.
  def forge_commit_graph_tree(h, old_tree, new_tree)
    graph = h.dir / ".git" / "objects" / "info" / "commit-graph"
    data = graph.binread
    old_id = [old_tree].pack("H*")
    new_id = [new_tree].pack("H*")
    assert_equal [20, 20], [old_id.bytesize, new_id.bytesize], "SHA-1 tree ids"
    assert_equal 1, data.scan(old_id).size, "the tree is recorded exactly once"
    # Git writes the file read-only. Root writes over that anyway; a CI
    # runner's user cannot, so make it writable first.
    graph.chmod(0o600)
    graph.binwrite(data.sub(old_id, new_id))
  end

  # One hardening layer by itself: the hardened environment plus extra_env.
  def layer_output(h, args, extra_env = {})
    out, err, status = Open3.capture3(GitExec.git_env(h.dir).merge(extra_env),
      GitExec.resolve_git(h.dir), *args, chdir: h.dir.to_s, stdin_data: "", unsetenv_others: true)
    assert status.success?, err
    out
  end

  def test_commit_graph_cannot_swap_a_commits_tree
    # A planted commit-graph that records the base's tree for HEAD makes the
    # diff between the two commit ids (the only diff shape diff_commits
    # runs) list nothing, while git exits 0.
    hostile do |h|
      h.ci_edit!
      base_id, head_id = h.git("rev-parse", "base"), h.git("rev-parse", "HEAD")
      head_tree, base_tree = h.git("rev-parse", "HEAD^{tree}"), h.git("rev-parse", "base^{tree}")
      h.git("commit-graph", "write", "--reachable")
      forge_commit_graph_tree(h, head_tree, base_tree)
      out, status = h.plain("diff", "--name-only", base_id, head_id, "--")
      assert status.success? && out.empty?, "negative control: #{out.inspect}"
      assert_equal [CI], BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base")
      assert_read_ci_edit(h, "forged commit-graph")
      # Each layer is needed. Without the -c setting the graph is on by
      # default; an inherited GIT_TEST_COMMIT_GRAPH=1 that won over the
      # environment override would make git ignore core.commitGraph=false.
      full = GitExec.git_args("diff", "--name-only", base_id, head_id, "--")
      at = full.index("core.commitGraph=false")
      without_config = full[0...(at - 1)] + full[(at + 1)..]
      assert_equal "", layer_output(h, without_config), "without core.commitGraph=false"
      assert_equal "", layer_output(h, full, "GIT_TEST_COMMIT_GRAPH" => "1"), "GIT_TEST_COMMIT_GRAPH=1"
      assert_equal "#{CI}\n", layer_output(h, full)
      # The build tool's own override wins over an inherited value.
      begin
        saved = ENV["GIT_TEST_COMMIT_GRAPH"]
        ENV["GIT_TEST_COMMIT_GRAPH"] = "1"
        assert_equal [CI], BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base")
      ensure
        ENV["GIT_TEST_COMMIT_GRAPH"] = saved
      end
    end
  end

  def test_binary_attribute_cannot_hide_ci_workflow_lines
    hostile do |h|
      h.ci_edit!
      [["#{CI} -diff\n", nil], ["#{CI} diff=bin\n", %w[diff.bin.binary true]]].each do |attributes, config|
        h.write(".git/info/attributes", attributes)
        h.git("config", *config) if config
        out, = h.plain("diff", "--unified=0", "base...HEAD", "--", CI)
        assert_includes out, "Binary files", "negative control: #{attributes.inspect}"
        assert_read_ci_edit(h, attributes)
      end
    end
  end

  def test_relocated_work_tree_cannot_empty_answers
    hostile do |h|
      h.ci_edit!
      h.git("config", "core.worktree", h.dir.parent.to_s)
      h.git("config", "diff.relative", "true")
      out, status = h.plain("diff", "--name-only", "base...HEAD", "--")
      assert status.success? && out.empty?, "negative control"
      assert_equal [CI], BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base")
      assert_read_ci_edit(h, "relocated work tree")
      # Each of the two layers keeps the answer whole by itself.
      ["--work-tree=.", "--no-relative"].each do |dropped|
        args = GitExec.git_args("diff", "--name-only", "base", "HEAD", "--") - [dropped]
        out, _err, status = Open3.capture3(GitExec.git_env(h.dir), GitExec.resolve_git(h.dir),
          *args, chdir: h.dir.to_s, stdin_data: "", unsetenv_others: true)
        assert status.success?, "without #{dropped}"
        assert_equal "#{CI}\n", out, "without #{dropped}"
      end
    end
  end

  # The fail-closed fallback also answers "full rebuild", so a test that
  # checks only that answer cannot tell a read patch from an unreadable one.
  # This helper checks that the hardened git really read the edit's hunk.
  def assert_read_ci_edit(h, label)
    patch = CIWorkflow.file_diff(h.dir, "base", CI)
    refute_nil patch, "#{label}: the patch was unreadable"
    assert_includes patch, "+    runs-on: ubuntu-24.04\n", label
    assert CIWorkflow.analyze_changes(h.dir, "base").requires_full_rebuild, label
  end

  def test_readable_patch
    assert CIWorkflow.readable_patch?("")
    assert CIWorkflow.readable_patch?("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n")
    refute CIWorkflow.readable_patch?("diff --git a/x b/x\nBinary files a/x and b/x differ\n")
    refute CIWorkflow.readable_patch?("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n")
  end

  def test_empty_patch_for_a_listed_ci_workflow_forces_a_full_rebuild
    # build.rb asks only after git listed ci.yml as changed, so an empty
    # patch here means the read went wrong, not that nothing changed. A repo
    # whose ci.yml did not change gives git's empty answer for real.
    hostile do |h|
      assert_equal "", CIWorkflow.file_diff(h.dir, "base", CI)
      change = CIWorkflow.analyze_changes(h.dir, "base")
      assert change.requires_full_rebuild
      assert_equal all_toolchains, change.toolchains
    end
  end

  def test_mode_only_ci_workflow_change_forces_a_full_rebuild
    hostile do |h|
      h.ci_edit!
      h.git("branch", "-f", "base")
      h.git("update-index", "--chmod=+x", CI)
      h.git("commit", "-qm", "mode only")
      assert_nil CIWorkflow.file_diff(h.dir, "base", CI)
      change = CIWorkflow.analyze_changes(h.dir, "base")
      assert change.requires_full_rebuild
      assert_equal all_toolchains, change.toolchains
    end
  end

  def test_missing_ci_workflow_blob_forces_a_full_rebuild
    hostile do |h|
      h.ci_edit!
      blob = h.git("rev-parse", "HEAD:#{CI}")
      h.claim_partial_clone(h.dir.to_s)
      h.drop_object(blob)
      assert_includes BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base"), CI
      assert CIWorkflow.analyze_changes(h.dir, "base").requires_full_rebuild
    end
  end

  def test_finish_does_not_wait_on_a_pipe_someone_else_holds_open
    reader, writer = IO.pipe
    thread = GitExec.quiet_reader(reader)
    started = Time.now
    assert_equal ["".b, false], GitExec.finish(thread, reader)
    assert_operator Time.now - started, :<, 3
  ensure
    writer&.close
  end

  def test_finish_returns_what_a_closed_pipe_held
    reader, writer = IO.pipe
    writer.write("all of it")
    writer.close
    assert_equal ["all of it", true], GitExec.finish(GitExec.quiet_reader(reader), reader)
  end

  # A "git" that exits at once but leaves a child holding its stdout and
  # stderr open: the read must end within the grace period and fail closed,
  # never come back as a short, successful answer.
  def test_capture_fails_closed_when_a_child_holds_the_pipe_after_git_exits
    skip "needs /bin/sh" if Gem.win_platform?
    Dir.mktmpdir do |dir|
      script = File.join(dir, "git")
      pid_file = File.join(dir, "child.pid")
      # The child only has to outlast the one-second grace; it is killed
      # below so it does not outlive the test.
      File.write(script, "#!/bin/sh\n/bin/sleep 8 &\necho $! > '#{pid_file}'\nprintf partial\nexit 0\n")
      File.chmod(0o755, script)
      git = GitExec::HostGit.new(program: script, env: {})
      started = Time.now
      result = GitExec.capture(git, dir, "rev-parse", "HEAD", timeout: 10)
      assert_operator Time.now - started, :<, 6
      refute result.ok
      assert result.timed_out
      assert_equal "".b, result.stdout
      assert_includes result.stderr, "output pipe stayed open"
    ensure
      if pid_file && File.exist?(pid_file)
        begin
          Process.kill("KILL", Integer(File.read(pid_file).strip))
        rescue Errno::ESRCH, ArgumentError
          nil
        end
      end
    end
  end

  # Control: the same shape, with no child left behind, is a plain success.
  def test_capture_reads_everything_when_git_closes_its_pipes
    skip "needs /bin/sh" if Gem.win_platform?
    Dir.mktmpdir do |dir|
      script = File.join(dir, "git")
      File.write(script, "#!/bin/sh\nprintf whole\nexit 0\n")
      File.chmod(0o755, script)
      result = GitExec.capture(GitExec::HostGit.new(program: script, env: {}), dir, "rev-parse", "HEAD", timeout: 10)
      assert result.ok
      refute result.timed_out
      assert_equal "whole", result.stdout
    end
  end

  def test_a_blocked_step_ends_diff_commits_at_once
    hostile do |h|
      fifo = h.root / "include.fifo"
      File.mkfifo(fifo.to_s)
      h.git("config", "include.path", fifo.to_s)
      started = Time.now
      result = GitExec.diff_commits(h.dir, "base", "HEAD", "--name-only", timeout: 0.5)
      refute result.ok
      assert result.timed_out
      assert_operator Time.now - started, :<, 1.4
    end
  end

  def test_blocking_config_include_times_out_to_a_full_rebuild
    hostile do |h|
      h.ci_edit!
      fifo = h.root / "include.fifo"
      File.mkfifo(fifo.to_s)
      h.git("config", "include.path", fifo.to_s)
      saved = CIWorkflow::DIFF_TIMEOUT_SECONDS
      CIWorkflow.send(:remove_const, :DIFF_TIMEOUT_SECONDS)
      CIWorkflow.const_set(:DIFF_TIMEOUT_SECONDS, 1)
      started = Time.now
      change = CIWorkflow.analyze_changes(h.dir, "base")
      assert change.requires_full_rebuild
      assert_equal all_toolchains, change.toolchains
      # One timeout in all: no later step or two-dot retry waits again.
      assert_operator Time.now - started, :<, 1.9
    ensure
      CIWorkflow.send(:remove_const, :DIFF_TIMEOUT_SECONDS)
      CIWorkflow.const_set(:DIFF_TIMEOUT_SECONDS, saved || 30)
    end
  end

  def test_shared_ci_workflow_edit_alone_plans_every_package
    hostile do |h|
      h.ci_edit!
      plan = h.root / "plan.json"
      env = {"BUNDLE_GEMFILE" => (TOOL_DIR / "Gemfile").to_s}
      _out, err, status = Open3.capture3(env, "bundle", "exec", RbConfig.ruby,
        (TOOL_DIR / "build.rb").to_s, "--root", h.dir.to_s, "--diff-base", "base",
        "--emit-plan", plan.to_s, chdir: TOOL_DIR.to_s)
      assert status.success?, err
      assert_nil JSON.parse(plan.read)["affected_packages"]
    end
  end

  # -- 7. Which git, and with what environment (issue #22382) -------------

  def fake_git(dir)
    FileUtils.mkdir_p(dir)
    path = File.join(dir, Gem.win_platform? ? "git.exe" : "git")
    File.write(path, "#!/bin/sh\nexit 0\n")
    File.chmod(0o755, path)
    path
  end

  # A repository root and a directory outside it, under a fresh temp dir.
  def layout
    Dir.mktmpdir do |dir|
      repo = File.join(dir, "work", "repo")
      outside = File.join(dir, "opt", "bin")
      FileUtils.mkdir_p([repo, outside])
      yield dir, repo, outside
    end
  end

  def symlink_or_skip(target, link)
    File.symlink(target, link)
  rescue NotImplementedError, SystemCallError
    skip "symlinks are not available here"
  end

  def test_resolve_git_finds_a_git_outside_the_repository
    layout do |_dir, repo, outside|
      program = fake_git(outside)
      assert_equal File.realpath(program), GitExec.resolve_git(repo, outside)
    end
  end

  def test_resolve_git_refuses_a_git_inside_the_repository
    layout do |_dir, repo, outside|
      fake_git(File.join(repo, "tools"))
      fake_git(outside)
      # Found first on PATH, inside the repository: refused, not skipped.
      path = [File.join(repo, "tools"), outside].join(File::PATH_SEPARATOR)
      assert_nil GitExec.resolve_git(repo, path)
      fake_git(repo)
      assert_nil GitExec.resolve_git(repo, repo)
    end
  end

  def test_resolve_git_compares_whole_components
    layout do |_dir, repo, _outside|
      sibling = "#{repo}2"
      program = fake_git(sibling)
      assert_equal File.realpath(program), GitExec.resolve_git(repo, sibling)
    end
  end

  def test_resolve_git_skips_relative_path_entries
    layout do |_dir, repo, outside|
      fake_git(repo)
      program = fake_git(outside)
      Dir.chdir(repo) do
        path = ["", ".", "tools", outside].join(File::PATH_SEPARATOR)
        assert_equal File.realpath(program), GitExec.resolve_git(repo, path)
        assert_nil GitExec.resolve_git(repo, ["", "."].join(File::PATH_SEPARATOR))
      end
    end
  end

  # A submodule: the root has a ".git" file, the checkout around it a ".git"
  # directory. The outer checkout's git is as planted as its own.
  def test_resolve_git_refuses_a_git_elsewhere_in_the_outer_checkout
    layout do |_dir, repo, outside|
      outer = File.dirname(repo)
      FileUtils.mkdir_p(File.join(outer, ".git"))
      File.write(File.join(repo, ".git"), "gitdir: ../.git/modules/repo\n")
      fake_git(File.join(outer, "tools"))
      program = fake_git(outside)
      assert_nil GitExec.resolve_git(repo, File.join(outer, "tools"))
      assert_equal File.realpath(program), GitExec.resolve_git(repo, outside)
    end
  end

  # --root names a directory with no ".git" of its own.
  def test_resolve_git_refuses_for_a_subdirectory_root
    layout do |_dir, repo, outside|
      FileUtils.mkdir_p([File.join(repo, ".git"), File.join(repo, "code")])
      root = File.join(repo, "code")
      fake_git(File.join(repo, "tools"))
      program = fake_git(outside)
      assert_nil GitExec.resolve_git(root, File.join(repo, "tools"))
      assert_equal File.realpath(program), GitExec.resolve_git(root, outside)
    end
  end

  # The root is a symlink inside another checkout: a git in that checkout is
  # refused although the resolved root is elsewhere.
  def test_resolve_git_refuses_the_checkout_around_the_root_as_given
    layout do |dir, repo, outside|
      holder = File.join(dir, "holder")
      FileUtils.mkdir_p(File.join(holder, ".git"))
      link = File.join(holder, "link")
      symlink_or_skip(repo, link)
      fake_git(File.join(holder, "tools"))
      program = fake_git(outside)
      assert_nil GitExec.resolve_git(link, File.join(holder, "tools"))
      assert_equal File.realpath(program), GitExec.resolve_git(link, outside)
    end
  end

  def test_repositories_above
    Dir.mktmpdir do |dir|
      base = File.realpath(dir)
      outer = File.join(base, "outer")
      inner = File.join(outer, "inner")
      FileUtils.mkdir_p(inner)
      assert_equal [inner], GitExec.repositories_above(inner)
      FileUtils.mkdir_p(File.join(outer, ".git"))
      assert_equal [outer], GitExec.repositories_above(inner)
      File.write(File.join(inner, ".git"), "gitdir: elsewhere\n")
      assert_equal [inner, outer], GitExec.repositories_above(inner)
    end
  end

  def test_resolve_git_refuses_when_nothing_resolves
    layout do |dir, repo, outside|
      assert_nil GitExec.resolve_git(repo, outside)
      fake_git(outside)
      assert_nil GitExec.resolve_git(File.join(dir, "missing"), outside)
    end
  end

  def test_resolve_git_refuses_a_symlink_into_the_repository
    layout do |_dir, repo, outside|
      planted = fake_git(File.join(repo, "tools"))
      symlink_or_skip(planted, File.join(outside, File.basename(planted)))
      assert_nil GitExec.resolve_git(repo, outside)
    end
  end

  def test_resolve_git_refuses_through_a_symlinked_root
    layout do |dir, repo, _outside|
      alias_root = File.join(dir, "alias")
      symlink_or_skip(repo, alias_root)
      fake_git(File.join(repo, "tools"))
      assert_nil GitExec.resolve_git(alias_root, File.join(repo, "tools"))
    end
  end

  def test_resolve_git_sees_an_outside_alias_into_the_repository
    # /x/link -> repo, PATH /x/link/bin, and repo/bin/git a symlink to a
    # program outside: neither the found spelling nor the resolved file is
    # inside, but the found file's directory is.
    layout do |dir, repo, outside|
      real = fake_git(outside)
      FileUtils.mkdir_p(File.join(repo, "bin"))
      symlink_or_skip(real, File.join(repo, "bin", File.basename(real)))
      symlink_or_skip(repo, File.join(dir, "link"))
      entry = File.join(dir, "link", "bin")
      assert_nil GitExec.resolve_git(repo, entry)
      stub_singleton(GitExec, :inside?, false) do
        assert_nil GitExec.resolve_git(repo, entry), "identity alone"
      end
      stub_singleton(GitExec, :shares_dir_with?, false) do
        assert_nil GitExec.resolve_git(repo, entry), "spelling alone"
      end
      assert_equal File.realpath(real), GitExec.resolve_git(repo, outside), "control"
    end
  end

  def test_resolve_git_relative_root_sees_a_planted_symlink_out
    layout do |_dir, repo, outside|
      real = fake_git(outside)
      FileUtils.mkdir_p(File.join(repo, "bin"))
      symlink_or_skip(real, File.join(repo, "bin", File.basename(real)))
      Dir.chdir(repo) do
        path = [File.join(repo, "bin"), outside].join(File::PATH_SEPARATOR)
        assert_nil GitExec.resolve_git(".", path)
        assert_equal File.realpath(real), GitExec.resolve_git(".", outside)
      end
    end
  end

  def test_resolve_git_refuses_a_symlinked_directory_under_an_alias
    # /x/link -> repo, PATH /x/link/out, repo/out -> an outside directory
    # holding git: the name "out" is read from the repository.
    layout do |dir, repo, outside|
      real = fake_git(outside)
      symlink_or_skip(outside, File.join(repo, "out"))
      symlink_or_skip(repo, File.join(dir, "link"))
      symlink_or_skip(File.join(dir, "link"), File.join(dir, "link2"))
      assert_nil GitExec.resolve_git(repo, File.join(dir, "link", "out"))
      assert_nil GitExec.resolve_git(repo, File.join(dir, "link2", "out"))
      assert_equal File.realpath(real), GitExec.resolve_git(repo, outside), "control"
    end
  end

  def test_resolve_git_refuses_a_chain_through_the_repository
    # /opt/bin/git -> repo/tools/git -> an outside program.
    layout do |dir, repo, outside|
      real = fake_git(File.join(dir, "elsewhere"))
      tools = File.join(repo, "tools")
      FileUtils.mkdir_p(tools)
      symlink_or_skip(real, File.join(tools, File.basename(real)))
      symlink_or_skip(File.join(tools, File.basename(real)), File.join(outside, File.basename(real)))
      assert_nil GitExec.resolve_git(repo, outside)
    end
  end

  def test_walks_outside
    layout do |dir, repo, _outside|
      FileUtils.mkdir_p(File.join(repo, "sub"))
      real = fake_git(File.join(dir, "opt2"))
      # Both spellings of the root, as resolve_git checks: the walk resolves
      # every symlink, and on macOS the temp dir itself is under one
      # (/var -> /private/var), so it never meets the unresolved spelling.
      root = File.realpath(repo)
      inside = ->(d) { GitExec.inside?(d, repo) || GitExec.inside?(d, root) }
      assert GitExec.walks_outside?(real, inside)
      # ".." after a hop climbs from the link's target: dir/up -> repo/sub.
      symlink_or_skip(File.join(repo, "sub"), File.join(dir, "up"))
      refute GitExec.walks_outside?(File.join(dir, "up", "..", "..", "opt2", File.basename(real)), inside)
      # A loop is refused at the hop limit.
      symlink_or_skip(File.join(dir, "b"), File.join(dir, "a"))
      symlink_or_skip(File.join(dir, "a"), File.join(dir, "b"))
      refute GitExec.walks_outside?(File.join(dir, "a", "git"), inside)
      # A missing name raises, and the caller refuses.
      assert_raises(SystemCallError) { GitExec.walks_outside?(File.join(dir, "missing", "git"), inside) }
      # Off Windows "c:x" is an ordinary relative name.
      unless Gem.win_platform?
        FileUtils.mkdir_p(File.join(dir, "c:x"))
        FileUtils.cp(real, File.join(dir, "c:x", "git"))
        symlink_or_skip("c:x/git", File.join(dir, "rel"))
        assert GitExec.walks_outside?(File.join(dir, "rel"), inside)
      end
    end
  end

  def test_resolve_git_runs_the_resolved_file
    layout do |dir, repo, outside|
      real = fake_git(File.join(dir, "real", "bin"))
      symlink_or_skip(real, File.join(outside, File.basename(real)))
      assert_equal File.realpath(real), GitExec.resolve_git(repo, outside)
    end
  end

  def test_identity_layer_refuses_on_its_own
    # With the spelling check switched off, the identity walk alone still
    # sees the git inside the root; with both off, the git is accepted.
    layout do |_dir, repo, _outside|
      tools = File.join(repo, "tools")
      fake_git(tools)
      stub_singleton(GitExec, :inside?, false) do
        assert_nil GitExec.resolve_git(repo, tools)
        stub_singleton(GitExec, :shares_dir_with?, false) do
          refute_nil GitExec.resolve_git(repo, tools)
        end
      end
    end
  end

  # The walk asks the identity question again at the file it reaches, so with
  # the walk in place no real layout shows whether the check on the program
  # still runs. Switch the walk off and answer "inside" for one path at a
  # time.
  def test_identity_check_on_each_path_refuses_on_its_own
    layout do |_dir, repo, outside|
      program = File.realpath(fake_git(outside))
      stub_singleton(GitExec, :walks_outside?, true) do
        [program, File.dirname(program)].each do |only|
          stub_singleton(GitExec, :shares_dir_with?, ->(path, _root) { path == only }) do
            assert_nil GitExec.resolve_git(repo, outside), only
          end
        end
        stub_singleton(GitExec, :shares_dir_with?, false) do
          assert_equal program, GitExec.resolve_git(repo, outside), "control"
        end
      end
    end
  end

  # A search directory whose name differs from the repository's only in case,
  # and is a symlink elsewhere: the walk reads no name from a directory that
  # looks like the repository and the resolved file is outside, so only the
  # check on the path as found refuses.
  def test_spelling_check_on_the_found_path_refuses_on_its_own
    layout do |_dir, repo, outside|
      program = fake_git(outside)
      alias_dir = File.join(File.dirname(repo), "Repo")
      # A case-insensitive disk cannot hold "repo" and "Repo" side by side.
      skip "case-insensitive file system" if File.exist?(alias_dir)
      symlink_or_skip(outside, alias_dir)
      assert_nil GitExec.resolve_git(repo, alias_dir)
      other = File.join(File.dirname(repo), "other")
      symlink_or_skip(outside, other)
      assert_equal File.realpath(program), GitExec.resolve_git(repo, other), "control"
    end
  end

  def test_spelling_layer_ignores_case
    assert GitExec.inside?("/work/Repo/git", "/work/repo")
    assert GitExec.inside?("/work/repo", "/work/repo/")
    assert GitExec.inside?("C:\\Work\\Repo\\git.exe", "c:/work/repo")
    refute GitExec.inside?("/work/repo2/git", "/work/repo")
  end

  def test_identity_stat_error_refuses
    layout do |_dir, repo, outside|
      fake_git(outside)
      stub_singleton(GitExec, :shares_dir_with?, ->(*) { raise Errno::EACCES, "stat refused" }) do
        assert_nil GitExec.resolve_git(repo, outside)
      end
    end
  end

  def test_identity_walk_raises_rather_than_answering_false
    # File.identical? answers false when it cannot stat, which would read as
    # "not inside". The walk must stat first, so an unreadable step raises
    # and resolve_git refuses.
    layout do |dir, repo, _outside|
      assert_raises(SystemCallError) do
        GitExec.shares_dir_with?(File.join(dir, "gone", "bin", "git"), repo)
      end
      assert_raises(SystemCallError) do
        GitExec.shares_dir_with?(File.join(dir, "opt"), File.join(dir, "missing-root"))
      end
    end
  end

  def test_windows_resolved_program_must_be_an_exe
    layout do |dir, repo, outside|
      target = File.join(dir, "real", "git.cmd")
      FileUtils.mkdir_p(File.dirname(target))
      File.write(target, "@echo off\n")
      File.chmod(0o755, target)
      link = File.join(outside, "git.exe")
      symlink_or_skip(target, link)
      stub_singleton(GitExec, :windows?, true) do
        assert_nil GitExec.resolve_git(repo, outside)
        exe = File.join(dir, "real", "git.exe")
        File.write(exe, "")
        File.chmod(0o755, exe)
        File.delete(link)
        File.symlink(exe, link)
        assert_equal File.realpath(exe), GitExec.resolve_git(repo, outside)
      end
    end
  end

  def test_no_trustworthy_git_is_a_failed_result
    layout do |_dir, repo, _outside|
      stub_singleton(GitExec, :resolve_git, nil) do
        [GitExec.run_git(repo, "rev-parse", "HEAD"),
          GitExec.diff_commits(repo, "base", "HEAD", "--name-only")].each do |result|
          refute result.ok
          refute result.timed_out
          assert_equal GitExec::NO_GIT, result.stderr
        end
      end
    end
  end

  def test_runs_the_resolved_program_with_exactly_the_built_environment
    # The checked file is the file that runs, through the [program, argv0]
    # form (no shell, no PATH search), with unsetenv_others.
    layout do |_dir, repo, outside|
      program = fake_git(outside)
      seen = []
      fake = lambda do |*args, **opts, &_block|
        seen << [args, opts]
        GitExec::Result.new(stdout: "".b, stderr: "", ok: false, timed_out: false)
      end
      with_env("PATH" => outside) do
        stub_singleton(Open3, :popen3, fake) do
          GitExec.run_git(repo, "rev-parse", "HEAD")
        end
      end
      refute_empty seen
      args, opts = seen.first
      assert_equal GitExec.git_env(repo), args[0]
      assert_equal [File.realpath(program), File.realpath(program)], args[1]
      assert_equal true, opts[:unsetenv_others]
    end
  end

  def test_planted_git_in_the_repository_falls_back
    hostile do |h|
      planted_dir = h.dir / "tools"
      planted_dir.mkpath
      planted = planted_dir / "git"
      planted.write("#!/bin/sh\ntouch '#{h.marker}'\nexit 0\n")
      planted.chmod(0o755)
      with_env("PATH" => [planted_dir.to_s, ENV.fetch("PATH")].join(File::PATH_SEPARATOR)) do
        # Negative control: a plain lookup runs the planted git.
        system("git", "status", chdir: h.dir.to_s, out: File::NULL, err: File::NULL)
        assert h.tripped?, "negative control: PATH did not reach the planted git"
        assert_nil BuildTool::GitDiff.get_changed_files(h.dir.to_s, "base")
        refute h.tripped?, "the build tool ran a git from inside the repository"
      end
    end
  end

  # Two unrelated repositories; the block gets both Hostile values.
  def two_repositories
    hostile do |a|
      Dir.mktmpdir do |other|
        yield a, Hostile.new(other)
      end
    end
  end

  def plain_git(dir, *args)
    out, _err, _status = Open3.capture3("git", *args, chdir: dir.to_s)
    out.strip
  end

  def test_caller_git_dir_cannot_redirect_a_pass
    two_repositories do |a, b|
      b.write("code/packages/ruby/demo/ci.txt", "three\n")
      b.git("commit", "-qam", "b only")
      head_a = a.git("rev-parse", "HEAD")
      head_b = b.git("rev-parse", "HEAD")
      refute_equal head_a, head_b
      with_env("GIT_DIR" => (b.dir / ".git").to_s) do
        assert_equal head_b, plain_git(a.dir, "rev-parse", "HEAD"), "negative control"
        assert_equal head_a, GitExec.run_git(a.dir, "rev-parse", "HEAD").stdout.strip
      end
    end
  end

  def test_caller_index_file_cannot_redirect_a_pass
    two_repositories do |a, _b|
      elsewhere = File.join(File.dirname(a.dir.to_s), "elsewhere-index")
      with_env("GIT_INDEX_FILE" => elsewhere) do
        assert_equal elsewhere, plain_git(a.dir, "rev-parse", "--git-path", "index"), "negative control"
        assert_equal ".git/index",
          GitExec.run_git(a.dir, "rev-parse", "--git-path", "index").stdout.strip
      end
    end
  end

  def test_caller_work_tree_cannot_redirect_a_pass
    two_repositories do |a, b|
      with_env("GIT_WORK_TREE" => b.dir.to_s) do
        assert_equal File.realpath(b.dir), File.realpath(plain_git(a.dir, "rev-parse", "--show-toplevel")),
          "negative control"
        top = GitExec.run_git(a.dir, "rev-parse", "--show-toplevel").stdout.strip
        assert_equal File.realpath(a.dir), File.realpath(top)
      end
    end
  end

  def test_ceiling_stops_at_the_repository_root
    hostile do |h|
      inner = h.dir / "code"
      refute_empty plain_git(inner, "rev-parse", "--git-dir"), "negative control"
      refute GitExec.run_git(inner, "rev-parse", "--git-dir").ok
    end
  end

  def test_ceiling_holds_under_a_split_parent
    hostile do |h|
      inner = h.dir / "a:b" / "repo"
      inner.mkpath
      refute_empty plain_git(inner, "rev-parse", "--show-toplevel"), "negative control"
      result = GitExec.run_git(inner, "rev-parse", "--show-toplevel")
      refute result.ok
      assert_equal GitExec::NO_GIT, result.stderr
    end
  end
end
