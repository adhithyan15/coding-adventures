#!/usr/bin/env perl

# t/18-gitexec.t -- the hardened door to git
# ==========================================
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
#   2. Ratchet -- no source file but GitExec.pm and Executor.pm starts a
#      program.
#   3. Planted programs -- diff.external, textconv, fsmonitor, clean filters.
#   4. No fetch -- a planted upload-pack, and an https remote pointed at a
#      local listener with a cookie file aimed at a victim.
#   5. Submodules -- diff.submodule=diff would start an unhardened child.
#   6. Fail closed -- an unreadable or hidden ci.yml patch, or no change list
#      at all, means a full rebuild, and the CLI honours it.

use strict;
use warnings;
use FindBin qw($Bin);
use lib "$Bin/../lib";

use Test2::V0;
use File::Temp qw(tempdir);
use File::Path qw(make_path);
use Cwd ();
use File::Spec ();
use IO::Socket::INET ();
use IPC::Open3 qw(open3);
use POSIX qw(mkfifo);
use Symbol qw(gensym);
use Time::HiRes ();

use CodingAdventures::BuildTool;
use CodingAdventures::BuildTool::CIWorkflow ();
use CodingAdventures::BuildTool::GitDiff;
use CodingAdventures::BuildTool::GitExec ();
use CodingAdventures::BuildTool::Resolver;

my $CI   = CodingAdventures::BuildTool::CIWorkflow::ci_workflow_path();
my $LIB  = "$Bin/../lib/CodingAdventures";
my $DEMO = 'code/packages/ruby/demo/ci.txt';

# Git's reasons for refusing a lazy fetch: the first from GIT_NO_LAZY_FETCH
# (gits 2.44 to 2.55 print it), the second from the empty
# GIT_ALLOW_PROTOCOL. Newer gits refuse under GIT_NO_LAZY_FETCH without a
# word and report only the missing object, so a test proving *why* git
# failed also accepts stderr naming the object it dropped.
my @FETCH_REFUSED = ('lazy fetching disabled', 'not allowed');

my @GLOBAL = (
    '--no-pager', '--work-tree=.',
    '-c', 'core.fsmonitor=false', '-c', 'core.hooksPath=/dev/null',
    '-c', 'diff.submodule=short', '-c', 'core.alternateRefsCommand=',
    '-c', 'credential.helper=', '-c', 'core.askPass=',
    '-c', 'core.commitGraph=false', '-c', 'advice.graftFileDeprecated=false',
);

my @PROXIES = qw(HTTPS_PROXY https_proxy HTTP_PROXY http_proxy ALL_PROXY all_proxy);

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

# run_cmd -- run a program (list form, no shell) in $dir with %$env merged
# over the inherited environment (undef deletes a variable). Returns
# (stdout, stderr, exit status). Standard input is the null device.
sub run_cmd {
    my ($env, @cmd) = @_;
    local %ENV = %ENV;
    for my $key (keys %{$env}) {
        if (defined $env->{$key}) { $ENV{$key} = $env->{$key} }
        else                      { delete $ENV{$key} }
    }
    open(my $null, '<', File::Spec->devnull()) or die "null device: $!";
    my $err_file = File::Temp->new;
    my $out = gensym;
    my $pid = open3('<&' . fileno($null), $out, '>&' . fileno($err_file), @cmd);
    close($null);
    binmode($out);
    my $stdout = do { local $/; <$out> } // '';
    waitpid($pid, 0);
    my $status = $? >> 8;
    open(my $read_err, '<', $err_file->filename) or die "stderr: $!";
    my $stderr = do { local $/; <$read_err> } // '';
    return ($stdout, $stderr, $status);
}

my %QUIET_GIT = (
    GIT_CONFIG_NOSYSTEM => '1',
    GIT_CONFIG_GLOBAL   => File::Spec->devnull(),
    map { $_ => undef } @PROXIES,
);

# A two-commit repository, a trap script that leaves a marker, and an
# environment that ignores the runner's own git configuration.
package Hostile {
    use File::Path qw(make_path);
    use File::Basename qw(dirname);
    use File::Temp qw(tempdir);

    sub new {
        my ($class) = @_;
        my $root = tempdir(CLEANUP => 1);
        my $self = bless {
            root   => $root,
            dir    => "$root/repo",
            marker => "$root/trap-fired",
            trap   => "$root/trap.sh",
        }, $class;
        $self->write_abs($self->{trap},
            "#!/bin/sh\ntouch '$self->{marker}'\ncat \"\$1\" 2>/dev/null\nexit 0\n");
        chmod 0755, $self->{trap};
        make_path($self->{dir});
        $self->git('init', '-q', '-b', 'main');
        $self->write('code/packages/ruby/demo/BUILD', "bundle exec rake test\n");
        $self->write('code/packages/ruby/demo/ci.txt', "one\n");
        $self->git('add', '-A');
        $self->git('commit', '-qm', 'base');
        $self->git('branch', 'base');
        $self->write('code/packages/ruby/demo/BUILD', "bundle exec rake test\nstandardrb\n");
        $self->write('code/packages/ruby/demo/ci.txt', "two\n");
        $self->git('add', '-A');
        $self->git('commit', '-qm', 'change');
        return $self;
    }

    sub dir  { $_[0]{dir} }
    sub root { $_[0]{root} }
    sub trap { $_[0]{trap} }

    # git -- a setup command; dies on failure, returns trimmed stdout.
    sub git {
        my ($self, @args) = @_;
        return $self->git_in($self->{dir}, @args);
    }

    sub git_in {
        my ($self, $dir, @args) = @_;
        my ($out, $err, $status) = main::run_cmd(\%QUIET_GIT, 'git', '-C', $dir,
            '-c', 'user.name=t', '-c', 'user.email=t@example.invalid',
            '-c', 'commit.gpgsign=false', @args);
        die "git @args: $err" if $status != 0;
        $out =~ s/\s+\z//;
        return $out;
    }

    # plain -- the negative control: an unhardened git.
    sub plain {
        my ($self, $args, %extra_env) = @_;
        return main::run_cmd({ %QUIET_GIT, %extra_env }, 'git', '-C', $self->{dir}, @{$args});
    }

    # hardened -- git with exactly the given hardened arguments and the
    # hardened environment plus %extra_env: one layer at a time.
    sub hardened {
        my ($self, $args, %extra_env) = @_;
        return main::run_cmd(
            { %QUIET_GIT, %CodingAdventures::BuildTool::GitExec::HARDENED_ENV, %extra_env },
            'git', '-C', $self->{dir}, @{$args},
        );
    }

    sub write {
        my ($self, $rel, $body) = @_;
        $self->write_abs("$self->{dir}/$rel", $body);
    }

    sub write_abs {
        my ($self, $path, $body) = @_;
        make_path(dirname($path));
        open(my $fh, '>', $path) or die "write $path: $!";
        binmode($fh);
        print {$fh} $body;
        close($fh) or die "close $path: $!";
    }

    sub tripped {
        my ($self) = @_;
        return 0 unless -e $self->{marker};
        unlink $self->{marker};
        return 1;
    }

    sub drop_object {
        my ($self, $oid) = @_;
        my $path = "$self->{dir}/.git/objects/" . substr($oid, 0, 2) . '/' . substr($oid, 2);
        unlink $path or die "drop $oid: $!";
    }

    sub claim_partial_clone {
        my ($self, $url) = @_;
        $self->git('config', 'core.repositoryformatversion', '1');
        $self->git('config', 'extensions.partialClone', 'origin');
        $self->git('config', 'remote.origin.promisor', 'true');
        $self->git('config', 'remote.origin.url', $url);
    }

    # ci_edit -- make ci.yml's last commit a shared (non-toolchain) edit.
    sub ci_edit {
        my ($self) = @_;
        $self->write($CI, "jobs:\n  build:\n    runs-on: ubuntu-latest\n");
        $self->git('add', '-A');
        $self->git('commit', '-qm', 'ci');
        $self->git('branch', '-f', 'base');
        $self->write($CI, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n");
        $self->git('add', '-A');
        $self->git('commit', '-qm', 'ci change');
        return $self;
    }
}

# hostile -- run $body with a fresh Hostile repository, or skip.
sub hostile {
    my ($name, $body) = @_;
    subtest $name => sub {
        skip_all('the planted traps are POSIX shell scripts') if $^O eq 'MSWin32';
        my (undef, undef, $status) = eval { run_cmd({}, 'git', '--version') };
        skip_all('git is not installed') if !defined $status || $status != 0;
        $body->(Hostile->new);
    };
}

sub changed_files {
    my ($h) = @_;
    my $gd = CodingAdventures::BuildTool::GitDiff->new(root => $h->dir, diff_base => 'base');
    return $gd->change_list;
}

sub file_diff {
    my ($h, $path) = @_;
    return CodingAdventures::BuildTool::CIWorkflow::_file_diff($h->dir, 'base', $path // $CI);
}

sub analyze {
    my ($h) = @_;
    return CodingAdventures::BuildTool::CIWorkflow::analyze_changes($h->dir, 'base');
}

sub all_toolchains {
    return CodingAdventures::BuildTool::CIWorkflow::unreadable_change()->{toolchains};
}

# failed_on_missing -- whether git failed on the dropped object: a stated
# refusal, or its id.
sub failed_on_missing {
    my ($stderr, $dropped) = @_;
    return 1 if grep { index($stderr, $_) >= 0 } @FETCH_REFUSED;
    return index($stderr, $dropped) >= 0;
}

# The fail-closed fallback also answers "full rebuild", so a test that checks
# only that answer cannot tell a read patch from an unreadable one. This
# checks that the hardened git really read the edit's hunk.
sub assert_read_ci_edit {
    my ($h, $label) = @_;
    my $patch = file_diff($h);
    ok(defined $patch, "$label: the patch was readable") or return;
    like($patch, qr/^\+    runs-on: ubuntu-24\.04$/m, "$label: the patch holds the edit");
    ok(analyze($h)->{requires_full_rebuild}, "$label: full rebuild");
}

# ---------------------------------------------------------------------------
# 1. Arguments and environment
# ---------------------------------------------------------------------------

subtest 'diff gets the global and the diff hardening' => sub {
    is(
        [ CodingAdventures::BuildTool::GitExec::git_args('diff', '--name-only', 'a', 'b', '--') ],
        [
            @GLOBAL, 'diff',
            qw(--no-ext-diff --no-textconv --submodule=short --ignore-submodules=none
               --no-color --text --no-relative --inter-hunk-context=0),
            '--name-only', 'a', 'b', '--',
        ],
    );
};

subtest 'other subcommands get the global hardening only' => sub {
    is([ CodingAdventures::BuildTool::GitExec::git_args('rev-parse', 'HEAD') ],
        [ @GLOBAL, 'rev-parse', 'HEAD' ]);
};

subtest 'the environment is built from nothing (#22382)' => sub {
    local $ENV{GIT_NO_LAZY_FETCH}     = '0';
    local $ENV{GIT_ALLOW_PROTOCOL}    = 'file:https';
    local $ENV{GIT_TEST_COMMIT_GRAPH} = '1';
    local $ENV{GIT_DIR}               = '/elsewhere';
    local $ENV{GIT_INDEX_FILE}        = '/elsewhere/index';
    local $ENV{SOME_OTHER_VARIABLE}   = 'dropped';
    my $dir = tempdir(CLEANUP => 1);
    make_path("$dir/repo");
    my %env = CodingAdventures::BuildTool::GitExec::git_env("$dir/repo");
    my %expected = (
        GIT_CONFIG_NOSYSTEM     => '1',
        GIT_CONFIG_GLOBAL       => '/dev/null',
        GIT_PAGER               => 'cat',
        LC_ALL                  => 'C',
        GIT_NO_LAZY_FETCH       => '1',
        GIT_ALLOW_PROTOCOL      => 'none',
        GIT_TERMINAL_PROMPT     => '0',
        GIT_OPTIONAL_LOCKS      => '0',
        GIT_NO_REPLACE_OBJECTS  => '1',
        GIT_GRAFT_FILE          => '/dev/null',
        GIT_TEST_COMMIT_GRAPH   => '0',
        GIT_CEILING_DIRECTORIES => Cwd::abs_path($dir),
    );
    $expected{SYSTEMROOT} = $ENV{SYSTEMROOT} if $^O eq 'MSWin32' && defined $ENV{SYSTEMROOT};
    is(\%env, \%expected, 'exactly the hardening and the ceiling, nothing inherited');
};

subtest 'no ceiling, no environment' => sub {
    my $dir = tempdir(CLEANUP => 1);
    is([ CodingAdventures::BuildTool::GitExec::git_env("$dir/missing") ], [], 'a missing root');
    is([ CodingAdventures::BuildTool::GitExec::git_env('/') ], [], 'a filesystem root');
    is([ CodingAdventures::BuildTool::GitExec::git_env(undef) ], [], 'no root');
    # Git splits GIT_CEILING_DIRECTORIES at ":" and ";", so such a parent
    # would stop being a ceiling.
    for my $name ('a:b', 'a;b') {
        my $root = "$dir/$name/repo";
        next unless eval { make_path($root); 1 } && -d $root;
        is([ CodingAdventures::BuildTool::GitExec::git_env($root) ], [], "a parent named $name");
    }
    make_path("$dir/plain/repo");
    ok(scalar CodingAdventures::BuildTool::GitExec::git_env("$dir/plain/repo"), 'control: a plain parent');
};

hostile 'git reads the null device, not the build tool standard input' => sub {
    my ($h) = @_;
    # A config include of /dev/stdin would read the build tool's input. Give
    # the test a pipe that never closes: if git inherited it, a stdin include
    # would block until the deadline.
    $h->git('config', 'include.path', '/dev/stdin');
    pipe(my $reader, my $writer) or die "pipe: $!";
    open(my $saved, '<&', \*STDIN) or die "dup: $!";
    open(STDIN, '<&', $reader) or die "reopen: $!";
    my $result = CodingAdventures::BuildTool::GitExec::run_git(
        $h->dir, 'rev-parse', ['--git-dir'], timeout => 5);
    open(STDIN, '<&', $saved) or die "restore: $!";
    close($writer);
    ok(!$result->{timed_out}, "git did not read the build tool's standard input");
    ok($result->{ok}, 'git answered');
};

hostile 'git gets no descriptor the build tool inherited' => sub {
    # A descriptor the build tool inherited from its own parent is not
    # close-on-exec. A config include of /dev/fd/N would read it. Here it
    # holds a line git cannot parse, so reading it makes git fail.
    my ($h) = @_;
    skip_all('no /dev/fd') unless -d '/dev/fd';
    my $file = $h->root . '/inherited';
    $h->write_abs($file, "this is [not config\n");
    my $inherited;
    {
        local $^F = 10_000;    # descriptors opened here stay open across exec
        open($inherited, '<', $file) or die "open: $!";
    }
    my $fd = fileno($inherited);
    $h->git('config', 'include.path', "/dev/fd/$fd");
    my (undef, $err, $status) = $h->plain(['rev-parse', '--git-dir']);
    isnt($status, 0, "negative control: a plain git read descriptor $fd");
    like($err, qr/bad config|config/i, 'negative control: it failed on the inherited line');
    seek($inherited, 0, 0);
    my $result = CodingAdventures::BuildTool::GitExec::run_git(
        $h->dir, 'rev-parse', ['--git-dir'], timeout => 20);
    # What git does with an include it cannot open depends on the errno.
    # On Linux /dev/fd/N of a closed descriptor is ENOENT, which git skips
    # silently, so rev-parse answers. On macOS fdescfs answers EBADF, which
    # git treats as fatal ("unable to access '/dev/fd/5': Bad file
    # descriptor"). Either proves the descriptor was closed. Only reading the
    # inherited line ("bad config") or blocking on it would mean git saw it.
    ok(!$result->{timed_out}, "the build tool's git did not block on descriptor $fd");
    unlike($result->{stderr}, qr/bad config/i,
        "the build tool's git never read the contents of descriptor $fd");
    ok($result->{ok} || $result->{stderr} =~ /Bad file descriptor/,
        "it answered, or refused a descriptor it does not have: $result->{stderr}");
    close($inherited);
};

subtest 'a missing git or directory is a failure, not a crash' => sub {
    my $result = CodingAdventures::BuildTool::GitExec::run_git(
        "$Bin/no-such-directory", 'rev-parse', ['HEAD'], timeout => 5);
    ok(!$result->{ok});
    ok(!$result->{timed_out});
};

subtest 'file capture (the native Windows path) answers like the pipe path' => sub {
    # Windows cannot select() a pipe, so there git writes to temporary files
    # and the build tool polls for its exit. Choose that path here through
    # the capture option (no package variable is touched).
    # Callers pass the repository root (the ceiling stops git at it).
    my ($top) = run_cmd({}, 'git', '-C', $Bin, 'rev-parse', '--show-toplevel');
    $top =~ s/\s+\z//;
    my $ok = CodingAdventures::BuildTool::GitExec::run_git(
        $top, 'rev-parse', ['--is-inside-work-tree'], timeout => 20, capture => 'files');
    ok($ok->{ok} || $ok->{stderr} ne '', 'git ran and answered');
    ok(!$ok->{timed_out}, 'and did not time out');
    my $bad = CodingAdventures::BuildTool::GitExec::run_git(
        "$Bin/no-such-directory", 'rev-parse', ['HEAD'], timeout => 20, capture => 'files');
    my $diff = CodingAdventures::BuildTool::GitExec::diff_commits(
        $top, 'HEAD', 'HEAD', options => ['--name-only'], timeout => 20, capture => 'files');
    ok($diff->{ok} && !$diff->{timed_out}, 'diff_commits takes the option too');
    like(dies { CodingAdventures::BuildTool::GitExec::run_git(
        $Bin, 'rev-parse', ['HEAD'], capture => 'sockets') },
        qr/capture must be/, 'an unknown capture strategy is refused');
    ok(!$bad->{ok}, 'a missing directory fails');
    ok(!$bad->{timed_out}, 'without timing out');
    like($bad->{stderr}, qr/\S/, 'and git says why');
};

# ---------------------------------------------------------------------------
# 1b. Which git (issue #22382)
# ---------------------------------------------------------------------------

my $GIT_NAME = $^O eq 'MSWin32' ? 'git.exe' : 'git';

# fake_git -- an executable named git in $dir; returns its path.
sub fake_git {
    my ($dir) = @_;
    make_path($dir);
    my $path = File::Spec->catfile($dir, $GIT_NAME);
    open(my $fh, '>', $path) or die "cannot plant: $!";
    print {$fh} "#!/bin/sh\nexit 0\n";
    close($fh);
    chmod 0755, $path;
    return $path;
}

# layout -- a temp dir holding work/repo (the root) and opt/bin (outside).
sub layout {
    my $dir = Cwd::abs_path(tempdir(CLEANUP => 1));
    make_path("$dir/work/repo", "$dir/opt/bin");
    return ($dir, "$dir/work/repo", "$dir/opt/bin");
}

sub symlink_or_skip {
    my ($target, $link) = @_;
    return 1 if eval { symlink($target, $link) };
    skip_all('symlinks are not available here');
}

sub resolve { CodingAdventures::BuildTool::GitExec::resolve_git(@_) }

subtest 'a git outside the repository is found and resolved' => sub {
    my ($dir, $repo, $outside) = layout();
    my $real = fake_git("$dir/real/bin");
    symlink_or_skip($real, "$outside/$GIT_NAME");
    is(resolve($repo, $outside), $real, 'the symlink-free file is what runs');
};

subtest 'a git inside the repository is refused, not skipped' => sub {
    my ($dir, $repo, $outside) = layout();
    fake_git("$repo/tools");
    fake_git($outside);
    is(resolve($repo, "$repo/tools", $outside), undef, 'first on the search list, inside: refused');
    is(resolve($repo, $outside), File::Spec->catfile($outside, $GIT_NAME), 'control: outside alone is found');
    fake_git($repo);
    is(resolve($repo, $repo), undef, 'the root itself');
};

subtest 'whole components: a sibling named like the root is outside' => sub {
    my ($dir, $repo) = layout();
    my $sibling = fake_git("${repo}2");
    is(resolve($repo, "${repo}2"), $sibling);
};

subtest 'relative and empty search entries are skipped' => sub {
    my ($dir, $repo, $outside) = layout();
    fake_git($repo);
    my $git = fake_git($outside);
    my $here = Cwd::getcwd();
    chdir($repo) or die "chdir: $!";
    my $found = resolve($repo, '', '.', 'tools', $outside);
    my $none  = resolve($repo, '', '.');
    chdir($here) or die "chdir back: $!";
    is($found, $git, 'the absolute entry decides');
    is($none, undef, 'only relative entries: no git');
};

# A submodule: the root has a ".git" file, the checkout around it a ".git"
# directory. The outer checkout's git is as planted as its own.
subtest 'a git elsewhere in the outer checkout is refused' => sub {
    my ($dir, $repo, $outside) = layout();
    my $outer = "$dir/work";
    make_path("$outer/.git");
    open(my $fh, '>', "$repo/.git") or die "cannot write: $!";
    print {$fh} "gitdir: ../.git/modules/repo\n";
    close($fh);
    fake_git("$outer/tools");
    my $git = fake_git($outside);
    is(resolve($repo, "$outer/tools"), undef, 'submodule root');
    is(resolve($repo, $outside), $git, 'control: outside is found');
};

# --root names a directory with no ".git" of its own.
subtest 'a subdirectory root refuses the whole checkout' => sub {
    my ($dir, $repo, $outside) = layout();
    make_path("$repo/.git", "$repo/code");
    fake_git("$repo/tools");
    my $git = fake_git($outside);
    is(resolve("$repo/code", "$repo/tools"), undef);
    is(resolve("$repo/code", $outside), $git, 'control: outside is found');
};

subtest 'the checkout around the root as given is refused' => sub {
    my ($dir, $repo, $outside) = layout();
    make_path("$dir/holder/.git");
    symlink_or_skip($repo, "$dir/holder/link");
    fake_git("$dir/holder/tools");
    my $git = fake_git($outside);
    is(resolve("$dir/holder/link", "$dir/holder/tools"), undef);
    is(resolve("$dir/holder/link", $outside), $git, 'control: outside is found');
};

subtest 'every work tree above the root is listed' => sub {
    my ($dir) = layout();
    my $above = \&CodingAdventures::BuildTool::GitExec::_repositories_above;
    make_path("$dir/outer/inner");
    is([ $above->("$dir/outer/inner") ], ["$dir/outer/inner"], 'none: the start alone');
    make_path("$dir/outer/.git");
    is([ $above->("$dir/outer/inner") ], ["$dir/outer"]);
    open(my $fh, '>', "$dir/outer/inner/.git") or die "cannot write: $!";
    close($fh);
    is([ $above->("$dir/outer/inner") ], [ "$dir/outer/inner", "$dir/outer" ]);
};

subtest 'nothing to resolve is no git' => sub {
    my ($dir, $repo, $outside) = layout();
    is(resolve($repo, $outside), undef, 'no git on the list');
    fake_git($outside);
    is(resolve("$dir/missing", $outside), undef, 'a root that does not exist');
    is(resolve(undef, $outside), undef, 'no root');
};

subtest 'a symlink into the repository is refused' => sub {
    my ($dir, $repo, $outside) = layout();
    my $planted = fake_git("$repo/tools");
    symlink_or_skip($planted, "$outside/$GIT_NAME");
    is(resolve($repo, $outside), undef);
};

subtest 'a relative root still sees a planted symlink out' => sub {
    # The build tool's default root is '.'. A git planted in the checkout
    # as a symlink to a program outside it resolves outside, so only the
    # found spelling is inside, and only against the root made absolute.
    my ($dir, $repo, $outside) = layout();
    my $real = fake_git($outside);
    make_path("$repo/bin");
    symlink_or_skip($real, "$repo/bin/$GIT_NAME");
    my $here = Cwd::getcwd();
    chdir($repo) or die "chdir: $!";
    my $got = resolve('.', "$repo/bin", $outside);
    my $control = resolve('.', $outside);
    chdir($here) or die "chdir back: $!";
    is($got, undef, 'refused');
    is($control, $real, 'control: the outside git alone is accepted');
};

subtest 'an alias outside the checkout that leads into it is seen' => sub {
    # /x/link -> /x/work/repo, PATH /x/link/bin, and repo/bin/git a symlink
    # to a program outside: neither the found spelling nor the resolved file
    # is inside, but the found file's directory is.
    my ($dir, $repo, $outside) = layout();
    my $real = fake_git($outside);
    make_path("$repo/bin");
    symlink_or_skip($real, "$repo/bin/$GIT_NAME");
    symlink_or_skip($repo, "$dir/link");
    is(resolve($repo, "$dir/link/bin"), undef, 'refused');
    no warnings 'redefine';
    {
        local *CodingAdventures::BuildTool::GitExec::_inside = sub { 0 };
        is(resolve($repo, "$dir/link/bin"), undef, 'the identity check alone refuses');
    }
    {
        local *CodingAdventures::BuildTool::GitExec::_shares_dir_with = sub { 0 };
        is(resolve($repo, "$dir/link/bin"), undef, 'the spelling checks alone refuse');
    }
};

subtest 'a symlinked directory under an alias is seen' => sub {
    # /x/link -> repo, PATH /x/link/out, repo/out -> an outside directory
    # holding git: the name "out" is read from the repository.
    my ($dir, $repo, $outside) = layout();
    my $real = fake_git($outside);
    symlink_or_skip($outside, "$repo/out");
    symlink_or_skip($repo, "$dir/link");
    symlink_or_skip("$dir/link", "$dir/link2");
    is(resolve($repo, "$dir/link/out"), undef, 'one alias hop');
    is(resolve($repo, "$dir/link2/out"), undef, 'two alias hops');
    is(resolve($repo, $outside), $real, 'control');
};

subtest 'a chain through the repository is refused' => sub {
    # /opt/bin/git -> repo/tools/git -> an outside program.
    my ($dir, $repo, $outside) = layout();
    my $real = fake_git("$dir/elsewhere");
    make_path("$repo/tools");
    symlink_or_skip($real, "$repo/tools/$GIT_NAME");
    symlink_or_skip("$repo/tools/$GIT_NAME", "$outside/$GIT_NAME");
    is(resolve($repo, $outside), undef);
};

subtest '_walks_outside resolves hop by hop' => sub {
    my ($dir, $repo) = layout();
    make_path("$repo/sub");
    my $real = fake_git("$dir/opt2");
    my $walk = \&CodingAdventures::BuildTool::GitExec::_walks_outside;
    my $inside = sub { CodingAdventures::BuildTool::GitExec::_inside($_[0], $repo) };
    ok($walk->($real, $inside), 'a plain outside path');
    symlink_or_skip("$repo/sub", "$dir/up");
    ok(!$walk->("$dir/up/../../opt2/$GIT_NAME", $inside), '.. climbs from the target, through the repository');
    symlink_or_skip("$dir/b", "$dir/a");
    symlink_or_skip("$dir/a", "$dir/b");
    ok(!$walk->("$dir/a/git", $inside), 'a loop is refused');
    ok(dies { $walk->("$dir/missing/git", $inside) }, 'a missing name dies');
    if ($^O ne 'MSWin32') {
        make_path("$dir/c:x");
        my $copy = "$dir/c:x/git";
        open(my $fh, '>', $copy) or die $!;
        close($fh);
        symlink('c:x/git', "$dir/rel") or die $!;
        ok($walk->("$dir/rel", $inside), '"c:x" is an ordinary name off Windows');
    }
};

subtest 'a symlinked root is seen through' => sub {
    my ($dir, $repo) = layout();
    symlink_or_skip($repo, "$dir/alias");
    fake_git("$repo/tools");
    is(resolve("$dir/alias", "$repo/tools"), undef);
};

subtest 'the identity check refuses on its own' => sub {
    # With the spelling checks switched off, stat identity still sees the
    # git inside the root; with all three off, it is accepted.
    my ($dir, $repo) = layout();
    fake_git("$repo/tools");
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::_inside = sub { 0 };
    is(resolve($repo, "$repo/tools"), undef, 'identity alone refuses');
    local *CodingAdventures::BuildTool::GitExec::_shares_dir_with = sub { 0 };
    ok(defined resolve($repo, "$repo/tools"), 'control: with every check off it is accepted');
};

subtest 'each spelling check refuses on its own' => sub {
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::_shares_dir_with = sub { 0 };
    # As found: a git under the root that is a symlink to a file outside.
    # Only the found spelling is inside; the resolved file is not.
    {
        my ($dir, $repo, $outside) = layout();
        my $real = fake_git($outside);
        make_path("$repo/tools");
        symlink_or_skip($real, "$repo/tools/$GIT_NAME");
        is(resolve($repo, "$repo/tools"), undef, 'found inside, resolved outside: refused');
    }
    # Resolved: a search entry that is a symlink into the root. Only the
    # symlink-free spelling is inside.
    {
        my ($dir, $repo) = layout();
        fake_git("$repo/tools");
        symlink_or_skip("$repo/tools", "$dir/linkdir");
        is(resolve($repo, "$dir/linkdir"), undef, 'found outside, resolved inside: refused');
    }
};

# The walk asks the identity question again at the file it reaches, so with
# the walk in place no real layout shows whether the check on the program
# still runs. Switch the walk off and answer "inside" for one path at a time.
subtest 'the identity check on each path refuses on its own' => sub {
    my ($dir, $repo, $outside) = layout();
    my $program = fake_git($outside);
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::_walks_outside = sub { 1 };
    # Name each path as resolve_git will hand it over: through abs_path. On
    # Windows that is spelled with "/", while File::Spec->catfile spells
    # $program with "\", so comparing the planted spelling never matched.
    for my $only (map { Cwd::abs_path($_) } $program, $outside) {
        local *CodingAdventures::BuildTool::GitExec::_shares_dir_with =
            sub { $_[0] eq $only ? 1 : 0 };
        is(resolve($repo, $outside), undef, "only $only is inside");
    }
    local *CodingAdventures::BuildTool::GitExec::_shares_dir_with = sub { 0 };
    ok(defined resolve($repo, $outside), 'control: nothing inside');
};

# A search directory whose name differs from the repository's only in case,
# and is a symlink elsewhere: the walk reads no name from a directory that
# looks like the repository and the resolved file is outside, so only the
# check on the path as found refuses.
subtest 'the spelling check on the found path refuses on its own' => sub {
    my ($dir, $repo, $outside) = layout();
    fake_git($outside);
    # A case-insensitive disk cannot hold "repo" and "Repo" side by side.
    skip_all('case-insensitive file system') if -e "$dir/work/Repo";
    symlink_or_skip($outside, "$dir/work/Repo");
    is(resolve($repo, "$dir/work/Repo"), undef);
    symlink_or_skip($outside, "$dir/work/other");
    ok(defined resolve($repo, "$dir/work/other"), 'control');
};

subtest 'the spelling check ignores case and unifies slashes' => sub {
    my $inside = \&CodingAdventures::BuildTool::GitExec::_inside;
    ok($inside->('/work/Repo/git', '/work/repo'));
    ok($inside->('/work/repo', '/work/repo/'));
    ok($inside->('C:\\Work\\Repo\\git.exe', 'c:/work/repo'));
    ok($inside->('/anything', '/'), 'everything is inside the filesystem root');
    ok(!$inside->('/work/repo2/git', '/work/repo'));
};

subtest 'an identity step that cannot be answered refuses' => sub {
    my ($dir, $repo, $outside) = layout();
    fake_git($outside);
    my $walk = \&CodingAdventures::BuildTool::GitExec::_shares_dir_with;
    ok(dies { $walk->("$dir/gone/bin/git", $repo) }, 'a missing program dies, not "outside"');
    ok(dies { $walk->("$outside/$GIT_NAME", "$dir/missing-root") }, 'a missing root dies');
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::_shares_dir_with = sub { die "stat refused\n" };
    is(resolve($repo, $outside), undef, 'and resolve_git refuses');
};

subtest 'on Windows the resolved file must be an .exe' => sub {
    my ($dir, $repo, $outside) = layout();
    make_path("$dir/real");
    for my $name ('git.cmd', 'git.exe') {
        open(my $fh, '>', "$dir/real/$name") or die $!;
        close($fh);
        chmod 0755, "$dir/real/$name";
    }
    symlink_or_skip("$dir/real/git.cmd", "$outside/git.exe");
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::_windows = sub { 1 };
    is(resolve($repo, $outside), undef, 'git.exe resolving to git.cmd is refused');
    unlink("$outside/git.exe");
    symlink("$dir/real/git.exe", "$outside/git.exe") or die $!;
    is(resolve($repo, $outside), File::Spec->catfile($dir, 'real', 'git.exe'), 'control: an .exe is accepted');
};

subtest 'no trustworthy git is a failed result' => sub {
    my ($dir, $repo) = layout();
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::resolve_git = sub { undef };
    for my $capture ('pipes', 'files') {
        my $run = CodingAdventures::BuildTool::GitExec::run_git($repo, 'rev-parse', ['HEAD'], capture => $capture);
        ok(!$run->{ok} && !$run->{timed_out}, "$capture: run_git failed, not timed out");
        like($run->{stderr}, qr/no trustworthy git/, "$capture: and says why");
        # diff_commits reports its first step's failure as an unresolved side.
        my $diff = CodingAdventures::BuildTool::GitExec::diff_commits($repo, 'base', 'HEAD', capture => $capture);
        ok(!$diff->{ok} && !$diff->{timed_out}, "$capture: diff_commits failed, not timed out");
    }
};

subtest 'the resolved program runs with exactly the built environment' => sub {
    my ($dir, $repo, $outside) = layout();
    my $git = fake_git($outside);
    local $ENV{PATH} = $outside;
    my @seen;
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::_spawn = sub { @seen = @_; die "stop\n" };
    local *CodingAdventures::BuildTool::GitExec::_capture_files = sub { @seen = @_; return { ok => 0 } };
    CodingAdventures::BuildTool::GitExec::run_git($repo, 'rev-parse', ['HEAD'], capture => 'pipes');
    my %want = CodingAdventures::BuildTool::GitExec::git_env($repo);
    is($seen[0], \%want, 'pipes: the built environment');
    is($seen[1], $git, 'pipes: the resolved absolute program');
    @seen = ();
    CodingAdventures::BuildTool::GitExec::run_git($repo, 'rev-parse', ['HEAD'], capture => 'files');
    is($seen[0], \%want, 'files: the built environment');
    is($seen[1][0], $git, 'files: the resolved absolute program');
};

hostile 'the spawned git sees exactly the built environment' => sub {
    my ($h) = @_;
    # Replace git with a script that prints its environment, then check
    # a variable set here never reaches it.
    my $bin = $h->root . '/envbin';
    make_path($bin);
    open(my $fh, '>', "$bin/git") or die $!;
    print {$fh} "#!/bin/sh\n/usr/bin/env\n";
    close($fh);
    chmod 0755, "$bin/git";
    local $ENV{PATH} = "$bin:$ENV{PATH}";
    local $ENV{LEAKED_INTO_GIT} = 'yes';
    for my $capture ('pipes', 'files') {
        my $result = CodingAdventures::BuildTool::GitExec::run_git(
            $h->dir, 'rev-parse', ['HEAD'], capture => $capture, timeout => 20);
        ok($result->{ok}, "$capture: the stand-in ran");
        my %env = map { /\A([^=]+)=(.*)\z/s ? ($1, $2) : () } split /\n/, $result->{stdout};
        delete @env{qw(PWD SHLVL _)};    # set by the shell itself
        is(\%env, { CodingAdventures::BuildTool::GitExec::git_env($h->dir) },
            "$capture: nothing inherited");
    }
};

hostile 'a planted git in the repository is never run' => sub {
    my ($h) = @_;
    my $tools = $h->dir . '/tools';
    make_path($tools);
    my $marker = $h->root . '/planted-ran';
    open(my $fh, '>', "$tools/git") or die $!;
    print {$fh} "#!/bin/sh\ntouch '$marker'\nexit 0\n";
    close($fh);
    chmod 0755, "$tools/git";
    local $ENV{PATH} = "$tools:$ENV{PATH}";
    run_cmd({}, 'git', 'status');
    ok(-e $marker, 'negative control: PATH reaches the planted git');
    unlink $marker;
    is(changed_files($h), undef, 'no change list');
    ok(!-e $marker, 'and the planted git never ran');
};

sub plain_in {
    my ($dir, @args) = @_;
    my ($out) = run_cmd({ %QUIET_GIT }, 'git', '-C', $dir, @args);
    $out =~ s/\s+\z//;
    return $out;
}

sub hardened_out {
    my ($dir, @args) = @_;
    my $result = CodingAdventures::BuildTool::GitExec::run_git($dir, 'rev-parse', [@args]);
    (my $out = $result->{stdout}) =~ s/\s+\z//;
    return $out;
}

hostile 'a caller GIT_DIR cannot redirect a pass' => sub {
    my ($a) = @_;
    my $b = Hostile->new;
    $b->write($DEMO, "three\n");
    $b->git('commit', '-qam', 'b only');
    my ($head_a, $head_b) = ($a->git('rev-parse', 'HEAD'), $b->git('rev-parse', 'HEAD'));
    isnt($head_a, $head_b);
    local $ENV{GIT_DIR} = $b->dir . '/.git';
    is(plain_in($a->dir, 'rev-parse', 'HEAD'), $head_b, 'negative control');
    is(hardened_out($a->dir, 'HEAD'), $head_a);
};

hostile 'a caller GIT_INDEX_FILE cannot redirect a pass' => sub {
    my ($h) = @_;
    my $elsewhere = $h->root . '/elsewhere-index';
    local $ENV{GIT_INDEX_FILE} = $elsewhere;
    is(plain_in($h->dir, 'rev-parse', '--git-path', 'index'), $elsewhere, 'negative control');
    is(hardened_out($h->dir, '--git-path', 'index'), '.git/index');
};

hostile 'a caller GIT_WORK_TREE cannot redirect a pass' => sub {
    my ($a) = @_;
    my $b = Hostile->new;
    local $ENV{GIT_WORK_TREE} = $b->dir;
    is(Cwd::abs_path(plain_in($a->dir, 'rev-parse', '--show-toplevel')), Cwd::abs_path($b->dir),
        'negative control');
    is(Cwd::abs_path(hardened_out($a->dir, '--show-toplevel')), Cwd::abs_path($a->dir));
};

hostile 'the ceiling stops at the repository root' => sub {
    my ($h) = @_;
    my $inner = $h->dir . '/code';
    isnt(plain_in($inner, 'rev-parse', '--git-dir'), '', 'negative control');
    ok(!CodingAdventures::BuildTool::GitExec::run_git($inner, 'rev-parse', ['--git-dir'])->{ok});
};

hostile 'a root under a split parent gets no git' => sub {
    my ($h) = @_;
    my $inner = $h->dir . '/a:b/repo';
    make_path($inner);
    isnt(plain_in($inner, 'rev-parse', '--show-toplevel'), '', 'negative control');
    my $result = CodingAdventures::BuildTool::GitExec::run_git($inner, 'rev-parse', ['--show-toplevel']);
    ok(!$result->{ok});
    like($result->{stderr}, qr/no trustworthy git/);
};

# ---------------------------------------------------------------------------
# 2. Ratchet
# ---------------------------------------------------------------------------
#
# launch_sites -- line numbers where Perl source could start a program:
#
#   `...`, qx(...), readpipe        a shell command
#   system, exec, fork, open2/3     a launching call
#   open with "-|", "|-", or a      a pipe open
#   string that starts or ends
#   with "|"
#   IPC::, Proc::, eval "..."       a launching library, or code from a string
#   'git' / "git"                   git named as a whole word
#
# POD and comment lines are skipped. This is a drift guard over the build
# tool's own source, not a sandbox: Perl can reach a program in ways no line
# scan sees (a symbolic reference, a string eval built in pieces).

my @LAUNCHERS = qw(BuildTool/GitExec.pm BuildTool/Executor.pm);

sub launch_sites {
    my ($source) = @_;
    my @hits;
    my $in_pod = 0;
    my $line_no = 0;
    for my $line (split /\n/, $source) {
        $line_no++;
        if ($line =~ /^=(\w+)/) { $in_pod = $1 ne 'cut'; next }
        next if $in_pod || $line =~ /^\s*#/;
        my $code = $line;
        $code =~ s/\s#\s.*\z//;
        push @hits, $line_no if $code =~ /['"]git['"]/;
        (my $bare = $code) =~ s/'(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*"/''/g;
        push @hits, $line_no
            if $bare =~ /`|\bqx\b|\breadpipe\b|\bsystem\b|\bexec\b|\bfork\b|\bopen[23]\b|\bIPC::|\bProc::|\beval\s*['"q]/
            || $code =~ /\bopen\s*\(?[^;]*['"](?:-\||\|-|\|[^'"]*|[^'"]*\|)['"]/;
    }
    return @hits;
}

subtest 'the ratchet detects planted launches' => sub {
    for my $planted (
        'my $x = `ls`;', 'my $x = qx(ls);', 'readpipe("ls");', 'system("ls");',
        'system "ls";', 'exec("ls");', 'my $pid = fork();', 'open3($i, $o, $e, "ls");',
        'open(my $fh, "-|", "ls");', "open(my \$fh, '|-', 'ls');", 'open(my $fh, "ls |");',
        'open(my $fh, "| ls");', 'IPC::Run::run(["ls"]);', 'eval "system 1";',
        'my @cmd = ("git", "status");', 'POSIX::_exit(0) unless fork;',
    ) {
        is([ launch_sites("use strict;\n$planted\n") ], [2], $planted);
    }
    is([ launch_sites("# system('ls')\n=pod\n\nsystem('ls')\n\n=cut\nmy \$s = 'a --system b';\n") ],
        [], 'comments, POD and words inside strings are not hits');
};

subtest 'only GitExec.pm and Executor.pm start programs' => sub {
    my @files;
    require File::Find;
    File::Find::find({ no_chdir => 1, wanted => sub { push @files, $_ if /\.pm\z/ } }, $LIB);
    ok(scalar(@files) > 10, 'found the modules');
    for my $file (sort @files) {
        (my $relative = $file) =~ s{\A\Q$LIB\E/}{};
        next if grep { $_ eq $relative } @LAUNCHERS;
        open(my $fh, '<', $file) or die "$file: $!";
        my $source = do { local $/; <$fh> };
        is([ launch_sites($source) ], [], "$relative starts no program");
    }
    open(my $fh, '<', "$Bin/../bin/build-tool") or die "bin/build-tool: $!";
    is([ launch_sites(do { local $/; <$fh> }) ], [], 'bin/build-tool starts no program');
};

# ---------------------------------------------------------------------------
# 3. Planted programs
# ---------------------------------------------------------------------------

hostile 'a patch diff runs no external diff or textconv' => sub {
    my ($h) = @_;
    for my $key (qw(diff.external diff.trap.textconv)) {
        $h->git('config', $key, $h->trap);
        $h->write('.git/info/attributes', "* diff=trap\n");
        $h->plain(['diff', '--unified=0', 'base...HEAD', '--', $DEMO]);
        ok($h->tripped, "negative control: $key fired");
        like(file_diff($h, $DEMO), qr/^\+two$/m, "$key: the patch was read");
        ok(!$h->tripped, "the build tool's patch diff did not run $key");
        $h->git('config', '--unset', $key);
    }
};

hostile 'the change list runs no fsmonitor' => sub {
    my ($h) = @_;
    $h->git('config', 'core.fsmonitor', $h->trap);
    $h->plain(['diff', '--name-only']);
    ok($h->tripped, 'negative control: core.fsmonitor fired');
    # run_git refuses a working-tree diff outright, so check the -c layer by
    # itself with the same arguments and environment.
    my (undef, undef, $status) = $h->hardened(
        [ CodingAdventures::BuildTool::GitExec::git_args('diff', '--name-only') ]);
    is($status, 0);
    ok(!$h->tripped, 'the hardened arguments did not run core.fsmonitor');
    is(changed_files($h), ['code/packages/ruby/demo/BUILD', $DEMO]);
    ok(!$h->tripped);
};

hostile 'no diff reads the working tree' => sub {
    my ($h) = @_;
    $h->git('commit', '--allow-empty', '-qm', 'fix..thing');
    $h->git('config', 'filter.t.clean', $h->trap);
    $h->write('.git/info/attributes', "* filter=t\n");
    my $stale = $h->dir . "/$DEMO";
    my $make_stale = sub { utime(1, 1, $stale) or die "utime: $!" };
    $make_stale->();
    $h->plain(['diff', '--name-only']);
    ok($h->tripped, 'negative control: filter.t.clean ran');
    for my $shape (['-G', 'x', 'HEAD', '--'], [':/fix..thing', '--']) {
        $make_stale->();
        $h->plain(['diff', '--name-only', @{$shape}]);
        ok($h->tripped, "negative control: @{$shape} reached the work tree");
    }
    for my $subcommand (qw(diff status ls-files add checkout fetch)) {
        like(dies { CodingAdventures::BuildTool::GitExec::run_git($h->dir, $subcommand, []) },
            qr/not allowed/, "run_git refuses $subcommand");
    }
    for my $option (qw(-G -O -S -l --output --cached --no-index x)) {
        like(dies {
            CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, 'base', 'HEAD',
                options => [$option]);
        }, qr/not allowed/, "diff_commits refuses $option");
    }
    for my $base ('base', ':/fix..thing', 'HEAD^{/fix..thing}', '-G', '--cached', 'x..y',
        '--default=HEAD', '--all') {
        for my $merge_base (1, 0) {
            $make_stale->();
            CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, $base, 'HEAD',
                options => ['--name-only'], merge_base => $merge_base);
            ok(!$h->tripped, "diff_commits($base, merge_base => $merge_base) ran no clean filter");
        }
    }
    for my $option_like ('-G', '--default=HEAD', '--all') {
        ok(!CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, $option_like, 'HEAD',
            options => ['--name-only'])->{ok}, "$option_like is not a revision");
    }
    my $result = CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, 'base', 'HEAD',
        options => ['--name-only']);
    ok($result->{ok});
    like($result->{stdout}, qr/ci\.txt/);
};

# ---------------------------------------------------------------------------
# 4. No fetch
# ---------------------------------------------------------------------------

# partial_clone_with_trapped_upload_pack -- make $h a partial clone whose
# upload-pack is the trap, drop one tree, and return that tree's id.
sub partial_clone_with_trapped_upload_pack {
    my ($h) = @_;
    my $tree = $h->git('rev-parse', 'HEAD:code/packages/ruby/demo');
    $h->claim_partial_clone($h->dir);
    $h->git('config', 'remote.origin.uploadpack', $h->trap);
    $h->git('config', 'protocol.file.allow', 'always');
    $h->drop_object($tree);
    $h->plain(['diff', '--name-only', 'base...HEAD', '--']);
    ok($h->tripped, 'negative control: a plain diff lazy-fetched');
    return $tree;
}

hostile 'no lazy fetch runs upload-pack' => sub {
    my ($h) = @_;
    my $tree = partial_clone_with_trapped_upload_pack($h);
    is(changed_files($h), undef, 'no change list');
    ok(!$h->tripped, "the build tool's git did not lazy-fetch");
    my $result = CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, 'base', 'HEAD',
        options => ['--name-only']);
    ok(!$result->{ok});
    ok(failed_on_missing($result->{stderr}, $tree), "refused: $result->{stderr}");
    ok(!$h->tripped);
};

hostile 'each fetch layer holds on its own' => sub {
    my ($h) = @_;
    my $tree = partial_clone_with_trapped_upload_pack($h);
    my @args = CodingAdventures::BuildTool::GitExec::git_args(
        'diff', '--name-only', 'base', 'HEAD', '--');
    my $diff = sub {
        my (%overrides) = @_;
        my (undef, $err, $status) = $h->hardened(\@args, %overrides);
        return ($err, $status, $h->tripped);
    };
    # Control: with both layers off, the rest of the hardening does not stop
    # the fetch. So a refusal below is that one layer's own.
    my (undef, undef, $tripped) = $diff->(GIT_NO_LAZY_FETCH => '0', GIT_ALLOW_PROTOCOL => 'file');
    ok($tripped, 'control: the hardened git with both layers off fetched');
    my %layers = (
        GIT_NO_LAZY_FETCH  => ['GIT_ALLOW_PROTOCOL', 'file', 'lazy fetching disabled'],
        GIT_ALLOW_PROTOCOL => ['GIT_NO_LAZY_FETCH', '0', 'not allowed'],
    );
    for my $kept (sort keys %layers) {
        my ($dropped, $value, $reason) = @{ $layers{$kept} };
        my ($err, $status, $fetched) = $diff->($dropped => $value);
        # A git without GIT_NO_LAZY_FETCH (before 2.44, unless backported)
        # fetches: only the protocol layer protects it, which the other pass
        # checks. Say so rather than pass quietly.
        if ($kept eq 'GIT_NO_LAZY_FETCH' && $fetched && index($err, $reason) < 0) {
            note('this git ignores GIT_NO_LAZY_FETCH');
            diag('this git ignores GIT_NO_LAZY_FETCH; only GIT_ALLOW_PROTOCOL protects it');
            next;
        }
        isnt($status, 0, "$kept alone: git failed");
        ok(!$fetched, "$kept alone stopped upload-pack");
        # Gits from 2.56 refuse under GIT_NO_LAZY_FETCH without a word and
        # name only the missing object.
        ok(index($err, $reason) >= 0 || ($kept eq 'GIT_NO_LAZY_FETCH' && index($err, $tree) >= 0),
            "$kept alone failed for its own reason: $err");
    }
};

hostile 'no https request' => sub {
    my ($h) = @_;
    my $server = IO::Socket::INET->new(
        LocalAddr => '127.0.0.1', LocalPort => 0, Listen => 5, Proto => 'tcp', ReuseAddr => 1,
    ) or die "listen: $!";
    my $port = $server->sockport;
    # A child accepts and at once closes every connection (so git never waits
    # on a TLS handshake), and reports each one as a byte on a pipe.
    pipe(my $seen, my $report) or die "pipe: $!";
    my $acceptor = fork();
    die "fork: $!" unless defined $acceptor;
    if (!$acceptor) {
        close($seen);
        while (my $client = $server->accept) {
            syswrite($report, 'x');
            close($client);
        }
        POSIX::_exit(0);
    }
    close($report);
    close($server);
    $seen->blocking(0);
    my $connections = sub {
        Time::HiRes::sleep(0.3);
        my $got = sysread($seen, my $bytes, 4096);
        return $got || 0;
    };
    my $victim = $h->root . '/victim';
    $h->write_abs($victim, 'victim-original');
    my $blob = $h->git('rev-parse', "base:$DEMO");
    $h->claim_partial_clone("https://127.0.0.1:$port/repo");
    $h->git('config', 'http.cookieFile', $victim);
    $h->git('config', 'http.saveCookies', 'true');
    $h->git('config', 'http.sslVerify', 'false');
    $h->drop_object($blob);
    $h->plain(['diff', '--unified=0', 'base...HEAD', '--', $DEMO],
        GIT_ALLOW_PROTOCOL => 'https', GIT_TERMINAL_PROMPT => '0');
    ok($connections->() > 0, 'negative control: a plain diff tried to fetch over https');
    {
        local @ENV{@PROXIES};
        delete @ENV{@PROXIES};
        is(file_diff($h, $DEMO), undef, 'no patch without the blob');
    }
    is($connections->(), 0, "the build tool's git made no https connection");
    open(my $fh, '<', $victim) or die "victim: $!";
    is(do { local $/; <$fh> }, 'victim-original', 'the cookie file is untouched');
    kill 'KILL', $acceptor;
    waitpid($acceptor, 0);
};

# ---------------------------------------------------------------------------
# 5. Submodules
# ---------------------------------------------------------------------------

hostile 'a submodule diff starts no unhardened child' => sub {
    my ($h) = @_;
    my $sub = $h->root . '/sub';
    make_path($sub);
    $h->git_in($sub, 'init', '-q', '-b', 'main');
    $h->write_abs("$sub/f.txt", "a\n");
    $h->git_in($sub, 'add', '-A');
    $h->git_in($sub, 'commit', '-qm', 'a');
    $h->git('-c', 'protocol.file.allow=always', 'submodule', 'add', '-q', $sub, 'vendored');
    $h->git('commit', '-qm', 'add submodule');
    $h->git('branch', '-f', 'base');
    $h->write('vendored/f.txt', "b\n");
    $h->git_in($h->dir . '/vendored', 'commit', '-qam', 'change inside');
    $h->git('commit', '-qam', 'bump submodule');
    $h->git('config', 'diff.submodule', 'diff');
    $h->git_in($h->dir . '/vendored', 'config', 'diff.external', $h->trap);
    $h->plain(['diff', '--no-ext-diff', 'base...HEAD', '--', 'vendored']);
    ok($h->tripped, 'negative control: the submodule child diff ran diff.external');
    ok(defined file_diff($h, 'vendored'), 'the submodule patch was read');
    ok(!$h->tripped, "the build tool's diff started no unhardened submodule child diff");
};

# ---------------------------------------------------------------------------
# 6. Fail closed
# ---------------------------------------------------------------------------

subtest 'an unreadable ci.yml patch forces a full rebuild' => sub {
    my $not_a_repo = tempdir(CLEANUP => 1);
    is(CodingAdventures::BuildTool::CIWorkflow::_file_diff($not_a_repo, 'base', $CI), undef);
    my $change = CodingAdventures::BuildTool::CIWorkflow::analyze_changes($not_a_repo, 'base');
    ok($change->{requires_full_rebuild});
    is($change->{toolchains}, all_toolchains());
    ok(scalar(keys %{ all_toolchains() }) > 5, 'every toolchain');
};

hostile 'a shared ci.yml edit needs a full rebuild in a clean repo' => sub {
    my ($h) = @_;
    $h->ci_edit;
    assert_read_ci_edit($h, 'clean repo');
};

hostile 'color config cannot hide ci.yml lines' => sub {
    my ($h) = @_;
    $h->ci_edit;
    for my $key (qw(color.diff color.ui)) {
        $h->git('config', $key, 'always');
        my ($out) = $h->plain(['diff', '--unified=0', 'base...HEAD', '--', $CI]);
        like($out, qr/\e\[/, "negative control: $key colored the patch");
        assert_read_ci_edit($h, $key);
        $h->git('config', '--unset', $key);
    }
};

hostile 'inter-hunk context cannot fuse ci.yml hunks' => sub {
    # diff.interHunkContext fuses nearby hunks even under --unified=0, and
    # the unchanged lines between them become context. A setup-python bump
    # and a shared "run:" edit two lines below then read as one python-only
    # hunk, and ci.yml no longer forces a full rebuild.
    my ($h) = @_;
    $h->ci_edit;
    my $steps = "jobs:\n  a:\n    steps:\n"
        . "      - uses: actions/setup-python\@%s\n"
        . "        name: x\n"
        . "        run: %s\n";
    $h->write($CI, sprintf($steps, 'v5', 'echo hi'));
    $h->git('commit', '-qam', 'ci base');
    $h->git('branch', '-f', 'base');
    $h->write($CI, sprintf($steps, 'v6', './evil.sh'));
    $h->git('commit', '-qam', 'ci edit');
    ok(analyze($h)->{requires_full_rebuild});
    $h->git('config', 'diff.interHunkContext', '5');
    my ($fused) = $h->plain(['diff', '--unified=0', 'base...HEAD', '--', $CI]);
    is(scalar(() = $fused =~ /\n@@ /g), 1, "negative control: the hunks fused\n$fused");
    ok(!CodingAdventures::BuildTool::CIWorkflow::analyze_patch($fused)->{requires_full_rebuild},
        'negative control: the fused hunk reads as python-only');
    my $patch = file_diff($h);
    ok(defined $patch);
    is(scalar(() = $patch =~ /\n@@ /g), 2, 'the build tool read two hunks');
    ok(analyze($h)->{requires_full_rebuild});
};

hostile 'grafts cannot hide committed changes' => sub {
    # .git/info/grafts rewrites a commit's parents for rev-parse, merge-base
    # and diff alike. Giving the base the branch's first commit X as a parent
    # moves the merge base forward to X, and the three-dot diff drops X's
    # changes (ci.yml included) while exiting 0.
    #
    #   honest:  P <- base <- X <- HEAD        grafted:  P <- X <- base
    #                                                         ^-- HEAD
    #
    # X also gets base's old parent P, or base and X would be each other's
    # ancestors. Git walks such a cycle by commit date, so the control would
    # pass or fail with the second the commits happened to land in.
    my ($h) = @_;
    $h->ci_edit;
    my $other = 'code/packages/ruby/other/x.txt';
    $h->write($other, "x\n");
    $h->git('add', '-A');
    $h->git('commit', '-qm', 'second package');
    my ($base, $x, $p) = map { $h->git('rev-parse', $_) } qw(base HEAD~1 base~1);
    $h->write('.git/info/grafts', "$base $x\n$x $p\n");
    my ($out, undef, $status) = $h->plain(['diff', '--name-only', 'base...HEAD', '--']);
    is($status, 0);
    is($out, "$other\n", 'negative control: the graft hid ci.yml');
    is(changed_files($h), [$CI, $other]);
    assert_read_ci_edit($h, 'grafts');
};

# forge_commit_graph_tree -- record $new_tree as the root tree of the commit
# whose tree is $old_tree. Git takes a commit's tree from
# .git/objects/info/commit-graph instead of reading the commit object, and
# does not check the file's trailing checksum when it loads it, so swapping
# the 20 bytes is enough.
sub forge_commit_graph_tree {
    my ($h, $old_tree, $new_tree) = @_;
    my $graph = $h->dir . '/.git/objects/info/commit-graph';
    open(my $in, '<:raw', $graph) or die "$graph: $!";
    my $data = do { local $/; <$in> };
    close($in);
    my ($old, $new) = (pack('H*', $old_tree), pack('H*', $new_tree));
    is([ length($old), length($new) ], [20, 20], 'SHA-1 tree ids');
    my $count = () = $data =~ /\Q$old\E/g;
    is($count, 1, 'the tree is recorded exactly once');
    $data =~ s/\Q$old\E/$new/;
    # Git writes the file read-only. Root writes over that anyway; a CI
    # runner's user cannot, so make it writable first.
    chmod 0600, $graph or die "chmod: $!";
    open(my $out, '>:raw', $graph) or die "$graph: $!";
    print {$out} $data;
    close($out) or die "close: $!";
}

hostile 'a forged commit-graph cannot swap a commit tree' => sub {
    # A planted commit-graph that records the base's tree for HEAD makes the
    # diff between the two commit ids (the only diff shape diff_commits
    # runs) list nothing, while git exits 0.
    my ($h) = @_;
    $h->ci_edit;
    my ($base_id, $head_id) = ($h->git('rev-parse', 'base'), $h->git('rev-parse', 'HEAD'));
    my ($head_tree, $base_tree) =
        ($h->git('rev-parse', 'HEAD^{tree}'), $h->git('rev-parse', 'base^{tree}'));
    $h->git('commit-graph', 'write', '--reachable');
    forge_commit_graph_tree($h, $head_tree, $base_tree);
    my ($out, undef, $status) = $h->plain(['diff', '--name-only', $base_id, $head_id, '--']);
    ok($status == 0 && $out eq '', "negative control: the forged graph hid the change ($out)");
    is(changed_files($h), [$CI]);
    assert_read_ci_edit($h, 'forged commit-graph');
    # Each layer is needed. Without the -c setting the graph is on by
    # default; an inherited GIT_TEST_COMMIT_GRAPH=1 that won over the
    # environment override would make git ignore core.commitGraph=false.
    my @full = CodingAdventures::BuildTool::GitExec::git_args(
        'diff', '--name-only', $base_id, $head_id, '--');
    my ($at) = grep { $full[$_] eq 'core.commitGraph=false' } 0 .. $#full;
    my @without_config = @full[ 0 .. $at - 2, $at + 1 .. $#full ];
    is(($h->hardened(\@without_config))[0], '', 'without core.commitGraph=false');
    is(($h->hardened(\@full, GIT_TEST_COMMIT_GRAPH => '1'))[0], '', 'GIT_TEST_COMMIT_GRAPH=1');
    is(($h->hardened(\@full))[0], "$CI\n", 'both layers');
    # The build tool's own override wins over an inherited value.
    local $ENV{GIT_TEST_COMMIT_GRAPH} = '1';
    is(changed_files($h), [$CI], 'an inherited GIT_TEST_COMMIT_GRAPH=1 loses');
};

hostile 'a binary attribute cannot hide ci.yml lines' => sub {
    my ($h) = @_;
    $h->ci_edit;
    for my $case (["$CI -diff\n", undef], ["$CI diff=bin\n", [qw(diff.bin.binary true)]]) {
        my ($attributes, $config) = @{$case};
        $h->write('.git/info/attributes', $attributes);
        $h->git('config', @{$config}) if $config;
        my ($out) = $h->plain(['diff', '--unified=0', 'base...HEAD', '--', $CI]);
        like($out, qr/Binary files/, "negative control: $attributes");
        assert_read_ci_edit($h, $attributes);
    }
};

hostile 'a relocated work tree cannot empty answers' => sub {
    my ($h) = @_;
    $h->ci_edit;
    $h->git('config', 'core.worktree', $h->root);
    $h->git('config', 'diff.relative', 'true');
    my ($out, undef, $status) = $h->plain(['diff', '--name-only', 'base...HEAD', '--']);
    ok($status == 0 && $out eq '', 'negative control: the answer is empty');
    is(changed_files($h), [$CI]);
    assert_read_ci_edit($h, 'relocated work tree');
    # Each of the two layers keeps the answer whole by itself.
    for my $dropped ('--work-tree=.', '--no-relative') {
        my @args = grep { $_ ne $dropped } CodingAdventures::BuildTool::GitExec::git_args(
            'diff', '--name-only', 'base', 'HEAD', '--');
        my ($answer, undef, $code) = $h->hardened(\@args);
        is($code, 0, "without $dropped: git succeeded");
        is($answer, "$CI\n", "without $dropped: the answer is whole");
    }
};

subtest 'readable patches' => sub {
    my $readable = \&CodingAdventures::BuildTool::CIWorkflow::_is_readable_patch;
    ok($readable->(''));
    ok($readable->("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n"));
    ok($readable->("@@ -1 +1 @@\n-a\n+b\n"));
    ok(!$readable->("diff --git a/x b/x\nBinary files a/x and b/x differ\n"));
    ok(!$readable->("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n"));
};

hostile 'an empty patch for a listed ci.yml forces a full rebuild' => sub {
    # GitDiff asks only after git listed ci.yml as changed, so an empty patch
    # here means the read went wrong, not that nothing changed. A repository
    # whose ci.yml did not change gives git's empty answer for real.
    my ($h) = @_;
    is(file_diff($h), '');
    my $change = analyze($h);
    ok($change->{requires_full_rebuild});
    is($change->{toolchains}, all_toolchains());
};

hostile 'a mode-only ci.yml change forces a full rebuild' => sub {
    my ($h) = @_;
    $h->ci_edit;
    $h->git('branch', '-f', 'base');
    $h->git('update-index', '--chmod=+x', $CI);
    $h->git('commit', '-qm', 'mode only');
    is(file_diff($h), undef);
    my $change = analyze($h);
    ok($change->{requires_full_rebuild});
    is($change->{toolchains}, all_toolchains());
};

hostile 'a missing ci.yml blob forces a full rebuild' => sub {
    my ($h) = @_;
    $h->ci_edit;
    my $blob = $h->git('rev-parse', "HEAD:$CI");
    $h->claim_partial_clone($h->dir);
    $h->drop_object($blob);
    ok((grep { $_ eq $CI } @{ changed_files($h) }), 'ci.yml is listed');
    ok(analyze($h)->{requires_full_rebuild});
};

hostile 'a blocked step ends diff_commits at once' => sub {
    my ($h) = @_;
    my $fifo = $h->root . '/include.fifo';
    mkfifo($fifo, 0600) or die "mkfifo: $!";
    $h->git('config', 'include.path', $fifo);
    my $started = Time::HiRes::time();
    my $result = CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, 'base', 'HEAD',
        options => ['--name-only'], timeout => 0.5);
    ok(!$result->{ok});
    ok($result->{timed_out});
    ok(Time::HiRes::time() - $started < 1.4, 'one deadline, not one per step');
};

hostile 'only a commit is a revision' => sub {
    # ^{commit} refuses a tree or a blob: a diff that starts from a tree has
    # no merge base to find, and is not the comparison the caller asked for.
    my ($h) = @_;
    for my $not_a_commit ('HEAD^{tree}', 'HEAD:code', "HEAD:$DEMO") {
        for my $merge_base (1, 0) {
            ok(!CodingAdventures::BuildTool::GitExec::diff_commits($h->dir, $not_a_commit, 'HEAD',
                options => ['--name-only'], merge_base => $merge_base)->{ok},
                "$not_a_commit is refused (merge_base => $merge_base)");
        }
    }
};

subtest 'a timed-out merge-base ends diff_commits' => sub {
    # The FIFO test blocks at the first step. This one lets the two
    # rev-parse steps answer and times out the merge-base step alone.
    my @asked;
    no warnings 'redefine';
    local *CodingAdventures::BuildTool::GitExec::run_git = sub {
        my (undef, $subcommand) = @_;
        push @asked, $subcommand;
        return { stdout => ('a' x 40) . "\n", stderr => '', ok => 1, timed_out => 0 }
            if $subcommand eq 'rev-parse';
        return { stdout => '', stderr => '', ok => 0, timed_out => 1 };
    };
    my $result = CodingAdventures::BuildTool::GitExec::diff_commits('.', 'base', 'HEAD',
        options => ['--name-only']);
    ok($result->{timed_out}, 'the timeout is reported, not a missing merge base');
    is(\@asked, [qw(rev-parse rev-parse merge-base)], 'no diff ran after it');
};

hostile 'a blocking config include times out to a full rebuild' => sub {
    my ($h) = @_;
    $h->ci_edit;
    my $fifo = $h->root . '/include.fifo';
    mkfifo($fifo, 0600) or die "mkfifo: $!";
    $h->git('config', 'include.path', $fifo);
    no warnings 'once';
    local $CodingAdventures::BuildTool::CIWorkflow::DIFF_TIMEOUT_SECONDS = 1;
    local $CodingAdventures::BuildTool::GitDiff::DIFF_TIMEOUT_SECONDS    = 1;
    my $started = Time::HiRes::time();
    my $change = analyze($h);
    ok($change->{requires_full_rebuild});
    is($change->{toolchains}, all_toolchains());
    # One timeout in all: no later step or two-dot retry waits again.
    ok(Time::HiRes::time() - $started < 1.9, 'one deadline in all');
    $started = Time::HiRes::time();
    is(changed_files($h), undef, 'no change list either');
    ok(Time::HiRes::time() - $started < 1.9, 'one deadline in all');
};

# run_tool -- the CLI's dry run over $h, returning (exit code, output).
sub run_tool {
    my ($h, %args) = @_;
    my $bt = CodingAdventures::BuildTool->new(
        root => $h->dir, diff_base => 'base', dry_run => 1, %args);
    my $output = '';
    open(my $capture, '>', \$output) or die "capture: $!";
    my $old = select $capture;
    my $exit = eval { $bt->run() };
    my $err = $@;
    select $old;
    close $capture;
    die $err if $err;
    return ($exit, $output);
}

hostile 'the CLI plans every package for a shared ci.yml edit alone' => sub {
    my ($h) = @_;
    $h->write('code/packages/ruby/other/BUILD', "true\n");
    $h->git('add', '-A');
    $h->git('commit', '-qm', 'second package');
    $h->ci_edit;
    my ($exit, $output) = run_tool($h);
    is($exit, 0);
    like($output, qr/ci\.yml changed in shared ways/, 'the shared edit was read');
    like($output, qr/demo/, 'the first package is planned');
    like($output, qr/other/, 'the second package is planned');
};

hostile 'the CLI plans every package when git gives no change list' => sub {
    my ($h) = @_;
    $h->write('code/packages/ruby/other/BUILD', "true\n");
    $h->git('add', '-A');
    $h->git('commit', '-qm', 'second package');
    $h->git('branch', '-f', 'base');
    my ($exit, $output) = run_tool($h, diff_base => 'no-such-ref');
    is($exit, 0);
    like($output, qr/no change list from git/, 'the missing list was noticed');
    like($output, qr/demo/, 'the first package is planned');
    like($output, qr/other/, 'the second package is planned');
    # The control: with a real base and no change, nothing is planned.
    ($exit, $output) = run_tool($h);
    is($exit, 0);
    like($output, qr/No packages changed/, 'control: an honest empty list builds nothing');
};

done_testing();
