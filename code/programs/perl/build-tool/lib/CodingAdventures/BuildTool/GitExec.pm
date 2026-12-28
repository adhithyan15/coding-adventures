package CodingAdventures::BuildTool::GitExec;

# GitExec.pm -- the build tool's one way to start git
# ===================================================
#
# Why one door
# ------------
#
# A repository's own configuration file, .git/config, can name programs for
# git to run while it only *reads*:
#
#   diff.external, diff.<driver>.command    an external diff program
#   diff.<driver>.textconv                  a filter run on each file's
#                                           content
#   core.fsmonitor                          a file-system monitor program
#   remote.<name>.uploadpack, core.sshCommand, credential helpers,
#   core.alternateRefsCommand               run by a fetch; a partial clone
#                                           fetches a missing object on
#                                           demand during a diff
#
# An earlier build step with write access to the checkout could plant any of
# these, and the build tool's next `git diff` would run it with the build
# tool's authority (issues #21793 and #21847). This module closes those
# doors for every git command the build tool runs, so no call site can
# forget. The Go, Python, Ruby, TypeScript and Rust build tools use the same
# arguments and environment.
#
# How
# ---
#
# Every command gets, before the subcommand:
#
#   -C <root>                         the repository root (instead of
#                                     changing the whole process's directory)
#   --no-pager
#   --work-tree=.                     the root is the work tree:
#                                     core.worktree in the repository's
#                                     config cannot move it to a parent,
#                                     which would make every path a
#                                     subdirectory path and empty every
#                                     answer
#   -c core.fsmonitor=false           no file-system monitor program
#   -c core.hooksPath=/dev/null       no hooks
#   -c diff.submodule=short           a submodule diff never starts a child
#                                     "git diff" inside the submodule, which
#                                     would not inherit --no-ext-diff and
#                                     would read the submodule's own config
#   -c core.alternateRefsCommand=     blanked fetch-time programs: a second
#   -c credential.helper=             layer, should a fetch ever get through
#   -c core.askPass=
#   -c core.commitGraph=false         a planted .git/objects/info/commit-graph
#                                     cannot swap the root tree (or the
#                                     parents) git uses for a commit
#   -c advice.graftFileDeprecated=false
#                                     GIT_GRAFT_FILE (below) makes git print
#                                     a deprecation hint on every call
#
# Command-line -c settings take precedence over every configuration file,
# so the repository cannot turn them back on; they also reach the child
# processes git starts. A diff also gets, right after `diff`:
#
#   --no-ext-diff --no-textconv     no external diff, no content filter
#   --submodule=short               no child diff inside a submodule
#   --ignore-submodules=none        .gitmodules "ignore = all" cannot hide a
#                                   changed submodule from the change list
#   --no-color --text               color.diff=always or a binary attribute
#                                   cannot turn a patch into text the caller
#                                   reads as "no changed lines"
#   --no-relative                   diff.relative cannot cut the change list
#                                   down to the current subdirectory
#   --inter-hunk-context=0          diff.interHunkContext cannot fuse nearby
#                                   hunks into one the ci.yml classifier
#                                   reads as a single toolchain's
#
# The environment is built from nothing (issue #22382): git sees exactly
# these variables and no others, so a caller's GIT_DIR, GIT_WORK_TREE,
# GIT_INDEX_FILE, GIT_CONFIG_PARAMETERS or GIT_EXEC_PATH cannot point a pass
# at another repository, index or program directory.
#
#   GIT_CONFIG_NOSYSTEM=1      no system gitconfig
#   GIT_CONFIG_GLOBAL=/dev/null  no global gitconfig either, and so no
#                              operator safe.directory (as in Go, #22197)
#   GIT_PAGER=cat              no pager program, even past --no-pager
#   LC_ALL=C                   untranslated messages, byte-order sorting
#   GIT_CEILING_DIRECTORIES=<parent of the resolved root>
#                              git never walks up out of the checkout to a
#                              repository above it. Git splits this list at
#                              ":" (";" on Windows), so a parent holding
#                              either is refused rather than half-honoured.
#   SYSTEMROOT                 Windows only: git for Windows needs it
#
# plus the hardening:
#
#   GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
#   GIT_ALLOW_PROTOCOL=none    no transport at all (git allows only the
#                              names listed, and none is a transport), which
#                              also stops older gits; repository config
#                              cannot widen it. Not empty: on Windows Perl
#                              hands a child no variable at all for an empty
#                              value, which would leave protocol.*.allow in
#                              charge again.
#   GIT_TERMINAL_PROMPT=0      never wait for a password
#   GIT_OPTIONAL_LOCKS=0       do not write the index while reading
#   GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
#   GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry
#   GIT_TEST_COMMIT_GRAPH=0    an inherited truthy value would turn the
#                              commit-graph back on over core.commitGraph
#
# These cover what repository configuration and info files can do. They are
# not a defence against someone who can rewrite .git outright: refs, packed
# refs and loose objects can make any diff say less. What stays true even
# then is that git starts no program and fetches nothing. A shallow
# repository (.git/shallow) is not refused here yet (issue #21855).
#
# Diffs go only through diff_commits, never run_git: a diff against the
# working tree or the index runs filter.<driver>.clean for files whose
# cached stat looks stale, and no -c setting can blank every driver name.
# diff_commits resolves each side to a commit id first (`git rev-parse
# --verify --quiet --end-of-options <rev>^{commit}`), takes the merge base
# itself when asked, and passes git exactly two object ids, so no spelling
# of a revision or option can turn it into a working-tree diff. Its options
# come from a fixed list.
#
# Which git (issue #22382)
# ------------------------
#
# Earlier build steps run pull-request code and can write anywhere in the
# checkout. So the build tool finds git itself, never through the shell or
# an exec-time PATH search:
#
#   1. Only absolute PATH entries are searched, and only for `git` (on
#      Windows `git.exe`; a .bat or .cmd would run through cmd.exe).
#   2. The program that runs is the found file with every symlink resolved
#      (Cwd::abs_path), passed to exec as an absolute path. On Windows the
#      resolved file must itself end in .exe.
#   3. A program that is, or lies under, the repository is refused. "The
#      repository" is every enclosing work tree of the root, not the root
#      alone (_repositories_above): a submodule, a nested worktree or a
#      --root subdirectory leaves no part of the outer checkout trusted.
#      Three checks, any one of which refuses. Each looks at three paths
#      (the file as found, the file resolved, and the found file's directory
#      resolved, so an alias outside the checkout that leads into it is
#      seen) against the work trees of both spellings of the root (as given,
#      made absolute, and resolved):
#
#        spelling    the folded paths (slashes unified, case ignored),
#                    compared on whole components: /work/repo2 is not
#                    inside /work/repo
#        resolved    the same comparison on the symlink-free paths
#        identity    stat of the root against stat of every directory above
#                    the program: a bind mount or a case-insensitive alias
#                    the spelling missed still matches
#                    (skipped where stat reports no inode numbers, as on
#                    older Windows perls; the other two checks still hold.
#                    There an alias no spelling undoes, such as a PATH entry
#                    written as a UNC admin share (\\localhost\C$\...) into
#                    a C:\ checkout, is not recognised. Only the operator's
#                    own PATH can name one.)
#
#      A step that cannot be answered (a stat that fails, a root that does
#      not resolve) also refuses.
#
# With no trustworthy git every call returns a failed result, exactly as if
# git were missing, and every caller already reads that as "build more".
#
# Out of scope, as for Go: a hard link to a file in the repository placed
# outside it, and a file or directory outside the checkout swapped between
# the check and the exec. Both need write access outside the checkout, which
# the threat here does not have.
#
# Git starts without a shell, with the null device as standard input, so a
# configuration include of /dev/stdin cannot read the build tool's input.
# On Unix it also starts in a session of its own (no controlling terminal,
# so an include of /dev/tty reads nothing) with every inherited descriptor
# above 2 closed (so an include of /dev/fd/3 reads nothing either). Every
# call has a deadline; a git that blocks (a FIFO include, say) is killed and
# the call reports timed_out.
#
# Every call returns a result hash:
#
#   { stdout => $bytes, stderr => $bytes, ok => 0|1, timed_out => 0|1 }
#
# ok is true only when git exited 0 within the deadline. Callers treat
# anything else as "no answer" and build more, never less.
#
# Native Windows Perl has no fork() worth the name and no select() on pipes
# (select() there only understands sockets, so every call would spin to its
# deadline and report timed_out, a full rebuild, slowly). So on Windows git
# starts through IPC::Open3 with its output going to two temporary files
# instead of pipes, and the build tool polls waitpid(WNOHANG) up to the
# deadline. There is no new session and inherited descriptors are kept.
# The `capture` option selects the path ('files' or 'pipes'; the default is
# 'files' on Windows only), so Linux tests can exercise it too. It is an
# option, not a package variable, so a test never has to reach into this
# module's state to choose it (CI-S16 R4).

use strict;
use warnings;
use Cwd ();
use File::Basename ();
use File::Spec ();
use File::Temp ();
use IO::Select ();
use IPC::Open3 qw(open3);
use POSIX ();
use Time::HiRes ();

our $VERSION = '0.01';

# Where git's output is captured through temporary files and a polled
# waitpid by default, because pipes cannot be select()ed (native Windows).
my $DEFAULT_CAPTURE = ($^O eq 'MSWin32') ? 'files' : 'pipes';

# The empty hooks directory. Git for Windows maps this spelling to NUL, so
# one spelling serves every platform.
my $NULL_DEVICE = '/dev/null';

# _windows -- whether this is native Windows. A function, not a constant,
# so a test on another platform can stand in for it.
sub _windows { return $^O eq 'MSWin32' }

our @GLOBAL_ARGS = (
    '--no-pager',
    '--work-tree=.',
    '-c', 'core.fsmonitor=false',
    '-c', "core.hooksPath=$NULL_DEVICE",
    '-c', 'diff.submodule=short',
    '-c', 'core.alternateRefsCommand=',
    '-c', 'credential.helper=',
    '-c', 'core.askPass=',
    '-c', 'core.commitGraph=false',
    '-c', 'advice.graftFileDeprecated=false',
);

our @DIFF_ARGS = qw(
    --no-ext-diff
    --no-textconv
    --submodule=short
    --ignore-submodules=none
    --no-color
    --text
    --no-relative
    --inter-hunk-context=0
);

our %HARDENED_ENV = (
    GIT_CONFIG_NOSYSTEM    => '1',
    GIT_CONFIG_GLOBAL      => $NULL_DEVICE,
    GIT_PAGER              => 'cat',
    # Untranslated messages and byte-order sorting, so what a caller reads
    # back does not depend on the operator's language (as the Go adapter).
    LC_ALL                 => 'C',
    GIT_NO_LAZY_FETCH      => '1',
    GIT_ALLOW_PROTOCOL     => 'none',
    GIT_TERMINAL_PROMPT    => '0',
    GIT_OPTIONAL_LOCKS     => '0',
    GIT_NO_REPLACE_OBJECTS => '1',
    GIT_GRAFT_FILE         => $NULL_DEVICE,
    GIT_TEST_COMMIT_GRAPH  => '0',
);

# The default deadline, in seconds, for one git command.
our $DEFAULT_TIMEOUT = 30;

# The only subcommands run_git runs: they read refs and objects, never the
# working tree or the index, so no clean filter or fsmonitor can run.
my %OBJECT_ONLY_SUBCOMMANDS = map { $_ => 1 } qw(rev-parse merge-base);

# The only options diff_commits passes on. Anything else could take a
# separate value (-G x, -O file, --output file) and change how git reads the
# arguments after it.
my %DIFF_OPTIONS = map { $_ => 1 } qw(--no-renames --name-only --name-status -z);
my $UNIFIED      = qr/\A--unified=[0-9]{1,4}\z/;
my $OBJECT_ID    = qr/\A(?:[0-9a-f]{40}|[0-9a-f]{64})\z/;

# Messages, kept together so they can be found and translated.
my %MESSAGE = (
    run_git_refused  => 'run_git: %s is not allowed; diffs use diff_commits',
    option_refused   => 'diff_commits: option %s is not allowed',
    unresolved       => 'unresolved revision',
    no_merge_base    => 'no merge base',
    no_null_device   => 'cannot open the null device: %s',
    start_failed     => 'cannot start git: %s',
    no_pipe          => 'cannot make a pipe: %s',
    no_fork          => 'cannot fork: %s',
    no_git           => 'no trustworthy git: none on an absolute PATH entry outside the checkout',
    unreadable       => 'cannot read git output: %s',
);

# git_args -- git's full argument list after `git -C <root>`.
#
#   git_args('diff', '--name-only', 'a', 'b', '--')
#   # => ('--no-pager', '--work-tree=.', '-c', 'core.fsmonitor=false', ...,
#   #     'diff', '--no-ext-diff', ..., '--inter-hunk-context=0',
#   #     '--name-only', 'a', 'b', '--')
sub git_args {
    my ($subcommand, @args) = @_;
    my @out = (@GLOBAL_ARGS, $subcommand);
    push @out, @DIFF_ARGS if $subcommand eq 'diff';
    push @out, @args;
    return @out;
}

# git_env -- the whole environment git runs with for a repository root, or
# the empty list when the root has no usable ceiling (it does not resolve,
# it is a filesystem root, or its parent holds a list separator).
#
#   git_env('/work/repo')
#   # => (%HARDENED_ENV, GIT_CEILING_DIRECTORIES => '/work')
sub git_env {
    my ($root) = @_;
    return () unless defined $root && length $root;
    my $real = Cwd::abs_path($root);
    return () unless defined $real && -d $real;
    my $parent = File::Basename::dirname($real);
    return () if $parent eq $real;
    (my $tail = $parent) =~ s/\A[A-Za-z]://;
    return () if $tail =~ /[:;]/;
    my %env = (%HARDENED_ENV, GIT_CEILING_DIRECTORIES => $parent);
    $env{SYSTEMROOT} = $ENV{SYSTEMROOT} if _windows() && defined $ENV{SYSTEMROOT};
    return %env;
}

# _fold -- a path spelled for comparison: forward slashes, no trailing
# slash, lower case (case-insensitive filesystems are common on every
# platform this runs on, and folding only ever refuses more).
sub _fold {
    my ($path) = @_;
    $path =~ s{\\}{/}g;
    $path =~ s{/+\z}{};
    return lc $path;
}

# _inside -- whether $path is $dir or lies under it, on whole components.
#
#   _inside('/work/repo/bin/git', '/work/repo')   # true
#   _inside('/work/repo2/git',    '/work/repo')   # false
#   _inside('/anything',          '/')            # true
sub _inside {
    my ($path, $dir) = map { _fold($_) } @_;
    return 1 if $dir eq '' || $path eq $dir;
    return index($path, "$dir/") == 0 ? 1 : 0;
}

# _shares_dir_with -- whether the root is the program's directory or one
# above it, by file identity. Dies when a stat fails, so an unanswerable
# step refuses instead of reading as "not inside".
sub _shares_dir_with {
    my ($program, $root) = @_;
    my @root = stat($root) or die "stat $root: $!\n";
    # No inode numbers: identity cannot be told, so this layer abstains.
    return 0 if !$root[1];
    my $current = $program;
    for (1 .. 4096) {
        my @here = stat($current) or die "stat $current: $!\n";
        return 1 if $here[0] == $root[0] && $here[1] == $root[1];
        my $up = File::Basename::dirname($current);
        return 0 if $up eq $current;
        $current = $up;
    }
    die "too deep: $program\n";
}

# _repositories_above -- every work tree holding $start (absolute),
# innermost first: each directory with a .git entry (a directory, or the
# file a submodule or linked worktree has), or $start alone when none has
# one. The repository being built can be nested (a submodule, a worktree
# inside another checkout, a --root subdirectory), and a build step there
# can write the outer checkout too. The same walk as the TypeScript tool's
# repositoriesAbove.
#
#   /work/outer/.git, /work/outer/sub/.git    (start /work/outer/sub)
#     ('/work/outer/sub', '/work/outer')
#   /work/plain                               (no .git above it)
#     ('/work/plain')
sub _repositories_above {
    my ($start) = @_;
    my @found;
    my $dir = $start;
    for (1 .. 4096) {
        # -e follows symlinks and is false on an error, so a dangling .git
        # link marks nothing.
        push @found, $dir if -e File::Spec->catfile($dir, '.git');
        my $up = File::Basename::dirname($dir);
        # Stop at the top, and never step to a relative name (dirname of a
        # bare drive can answer "."), which would be read against the
        # current directory.
        last if $up eq $dir || !File::Spec->file_name_is_absolute($up);
        $dir = $up;
    }
    return @found ? @found : ($start);
}

# The most symlink hops _walks_outside follows, as the kernel bounds a
# lookup (Linux allows 40).
my $MAX_SYMLINK_HOPS = 40;

# _drive -- a Windows drive prefix ("C:"), or '' (always '' off Windows,
# where "c:x" is an ordinary name).
sub _drive {
    my ($path) = @_;
    return '' unless _windows();
    return $path =~ /\A([A-Za-z]:)/ ? $1 : '';
}

# _names -- the names in a path, split only at this platform's separators
# (off Windows a backslash is an ordinary character).
sub _names {
    my ($path) = @_;
    return grep { length } split(_windows() ? qr{[\\/]} : qr{/}, $path);
}

# _walks_outside -- whether resolving $path reads every name from outside
# the root. The path is resolved as the kernel resolves it, one name and
# one symlink hop at a time; $inside->($dir) must be false for every
# directory a name is read from and for the file reached. A symlink is a
# name read from its directory, so a hop through the repository is seen
# even when the chain ends outside it:
#
#   /x/link -> /work/repo, PATH /x/link/out, /work/repo/out -> /tmp
#     reads "out" from /work/repo                           false
#   /opt/bin/git -> /work/repo/tools/git -> /tmp/x
#     reads "git" from /work/repo/tools                     false
#
# Anything it cannot follow refuses: too many hops or a drive-relative
# target (C:foo). A failed lstat or readlink dies, and the caller refuses.
sub _walks_outside {
    my ($path, $inside) = @_;
    my $drive = _drive($path);
    my $resolved = "$drive/";
    my @pending = _names(substr($path, length $drive));
    my $hops = 0;
    while (@pending) {
        my $name = shift @pending;
        next if $name eq '.';
        if ($name eq '..') {
            # $resolved holds no symlinks, so its parent is the real one.
            $resolved = File::Basename::dirname($resolved);
            next;
        }
        # Cygwin and MSYS are POSIX layers whose path layer still treats a
        # backslash as a separator: such a name would cross directories the
        # walk never checks, so it refuses.
        return 0 if index($name, "\\") >= 0 && $^O =~ /\A(?:cygwin|msys)\z/;
        return 0 if $inside->($resolved);
        my $candidate = $resolved =~ m{[\\/]\z} ? "$resolved$name" : "$resolved/$name";
        lstat($candidate) or die "lstat $candidate: $!\n";
        if (-l _) {
            return 0 if ++$hops > $MAX_SYMLINK_HOPS;
            my $target = readlink($candidate);
            die "readlink $candidate: $!\n" unless defined $target;
            my $target_drive = _drive($target);
            if (length $target_drive) {
                # C:foo is relative to a drive's current directory.
                return 0 unless substr($target, 2, 1) =~ m{[\\/]};
                $resolved = "$target_drive/";
                $target = substr($target, 2);
            }
            elsif ($target =~ (_windows() ? qr{\A[\\/]} : qr{\A/})) {
                $resolved = _drive($resolved) . '/';
            }
            unshift @pending, _names($target);
        }
        else {
            $resolved = $candidate;
        }
    }
    return $inside->($resolved) ? 0 : 1;
}

# resolve_git -- the absolute, symlink-free path of the git to run for a
# repository root, or undef. The search list defaults to PATH; a test
# passes its own instead of changing the process environment (CI-S16 R4).
#
#   PATH=.:/work/repo/bin:/usr/bin   (root /work/repo)
#   resolve_git('/work/repo')        # => '/usr/bin/git'
#
# The first absolute entry holding an executable git decides: if that git
# is inside the root it is refused, not skipped, so planting one cannot
# steer the search to a later entry either.
sub resolve_git {
    my ($root, @search) = @_;
    return undef unless defined $root && length $root;
    @search = File::Spec->path() unless @search;
    my $name = _windows() ? 'git.exe' : 'git';
    my $real_root = Cwd::abs_path($root);
    return undef unless defined $real_root && -d $real_root;
    my $found;
    for my $dir (@search) {
        next unless defined $dir && length $dir && File::Spec->file_name_is_absolute($dir);
        my $file = File::Spec->catfile($dir, $name);
        next unless -f $file && -x _;
        $found = $file;
        last;
    }
    return undef unless defined $found;
    my $program = Cwd::abs_path($found);
    return undef unless defined $program && -f $program && -x _;
    return undef if _windows() && $program !~ /\.exe\z/i;
    # Where the found file lives, with its directory's symlinks resolved: a
    # PATH entry that reaches the checkout through an alias outside it, its
    # git a symlink out again, is still a file in the checkout.
    my $home = Cwd::abs_path(File::Basename::dirname($found));
    return undef unless defined $home && -d $home;
    # Both spellings of the root: as given (made absolute, so a relative
    # root such as '.' still compares) and resolved.
    # Every enclosing work tree, found from the resolved root (compared by
    # spelling and identity) and from the root as given (spelling only: a
    # PATH entry written through the same alias is inside).
    my @trees     = _repositories_above($real_root);
    my @spellings = (@trees, _repositories_above(File::Spec->rel2abs($root)));
    my $spelled_inside = sub {
        my ($path) = @_;
        return scalar grep { _inside($path, $_) } @spellings;
    };
    # Dies when a stat fails (see _shares_dir_with).
    my $same_as_inside = sub {
        my ($path) = @_;
        return scalar grep { _shares_dir_with($path, $_) } @trees;
    };
    for my $path ($found, $program, $home) {
        return undef if $spelled_inside->($path);
    }
    for my $path ($program, $home) {
        my $shared = eval { $same_as_inside->($path) };
        return undef if !defined $shared || $shared;
    }
    # Every directory the lookup reads a name from, one hop at a time: a
    # chain through the repository that ends outside was still chosen by
    # the repository.
    my $inside_root = sub {
        my ($dir) = @_;
        return 1 if $spelled_inside->($dir);
        return $same_as_inside->($dir);
    };
    my $outside = eval { _walks_outside($found, $inside_root) };
    return undef unless $outside;
    # The platform's own spelling: Cwd::abs_path writes C:/... on Windows,
    # where the other ports (and a native caller) give C:\....  canonpath only
    # rewrites separators and drops "." here; the path is already resolved,
    # and on POSIX it is unchanged.
    return File::Spec->canonpath($program);
}

# run_git -- run rev-parse or merge-base, hardened. Any other subcommand
# dies (diffs use diff_commits).
#
#   run_git($root, 'rev-parse', ['--git-dir'], timeout => 5)
sub run_git {
    my ($cwd, $subcommand, $args, %opt) = @_;
    die sprintf($MESSAGE{run_git_refused}, $subcommand) . "\n"
        unless $OBJECT_ONLY_SUBCOMMANDS{$subcommand};
    return _capture($cwd, $subcommand, $args || [], $opt{timeout}, $opt{capture});
}

# diff_commits -- diff two commits, from base (or its merge base with head).
#
#   diff_commits($root, 'origin/main', 'HEAD',
#       options => ['--name-only', '-z'], merge_base => 1)
#   # git -C $root ... diff ... --name-only -z <merge-base id> <HEAD id> --
#
# merge_base => 1 (the default) is `git diff base...head`; 0 is `git diff
# base head`. Each side is resolved to a commit id first. When a side does
# not resolve, the result is a failure and no diff runs. Options outside the
# fixed list die.
#
# A step that times out ends the call at once with timed_out set, so a git
# that blocks costs one deadline, not one per step; callers must not retry a
# timed-out result either.
sub diff_commits {
    my ($cwd, $base, $head, %opt) = @_;
    my @options = @{ $opt{options} || [] };
    my @paths   = @{ $opt{paths}   || [] };
    my $merge_base = exists $opt{merge_base} ? $opt{merge_base} : 1;
    my $timeout = $opt{timeout};
    my $capture = $opt{capture};

    for my $option (@options) {
        next if $DIFF_OPTIONS{$option} || $option =~ $UNIFIED;
        die sprintf($MESSAGE{option_refused}, $option) . "\n";
    }

    my $base_id = _resolve_commit($cwd, $base, $timeout, $capture);
    return $base_id if ref $base_id;
    my $head_id = _resolve_commit($cwd, $head, $timeout, $capture);
    return $head_id if ref $head_id;

    if ($merge_base) {
        my $found = run_git($cwd, 'merge-base', [$base_id, $head_id],
            timeout => $timeout, capture => $capture);
        return $found if $found->{timed_out};
        ($base_id = $found->{stdout}) =~ s/\s+\z//;
        return _failure($MESSAGE{no_merge_base})
            unless $found->{ok} && $base_id =~ $OBJECT_ID;
    }

    return _capture($cwd, 'diff', [@options, $base_id, $head_id, '--', @paths],
        $timeout, $capture);
}

# _resolve_commit -- the commit id a revision names, or a failed result
# (timed_out set when git did not answer in time).
#
# The ^{commit} suffix refuses anything but a commit and, appended to every
# revision, already keeps one spelled like an option ("-G", "--default=HEAD")
# from matching an option. --end-of-options is a second layer for gits that
# parse options differently.
sub _resolve_commit {
    my ($cwd, $revision, $timeout, $capture) = @_;
    my $result = run_git(
        $cwd, 'rev-parse',
        ['--verify', '--quiet', '--end-of-options', "$revision^{commit}"],
        timeout => $timeout, capture => $capture,
    );
    return $result if $result->{timed_out};
    (my $oid = $result->{stdout}) =~ s/\s+\z//;
    return ($result->{ok} && $oid =~ $OBJECT_ID) ? $oid : _failure($MESSAGE{unresolved});
}

# _spawn -- start @argv with the null device as standard input and two
# fresh pipes as standard output and error. Returns ($pid, $out, $err) or
# dies.
#
# On Unix the child, before it execs git:
#
#   setsid()                    leaves the build tool's session, so git has
#                               no controlling terminal to open as /dev/tty
#   dup2 null, out, err → 0-2   its only standard streams
#   close every fd above 2      nothing the build tool inherited (a pipe, a
#                               file its own parent passed down) reaches git
#   %ENV = %$env                exactly the built environment, nothing kept
#   exec { $program } ...       the resolved absolute path: no shell, no
#                               PATH search; on failure, _exit(127) at once,
#                               so no END block or test harness runs twice
sub _spawn {
    my ($env, @argv) = @_;
    open(my $null, '<', File::Spec->devnull())
        or die sprintf($MESSAGE{no_null_device}, $!) . "\n";

    pipe(my $out, my $out_w) or die sprintf($MESSAGE{no_pipe}, $!) . "\n";
    pipe(my $err, my $err_w) or die sprintf($MESSAGE{no_pipe}, $!) . "\n";
    my %env = %{$env};
    my $pid = fork();
    die sprintf($MESSAGE{no_fork}, $!) . "\n" unless defined $pid;

    if ($pid == 0) {
        eval {
            POSIX::setsid();
            POSIX::dup2(fileno($null),  0) // die;
            POSIX::dup2(fileno($out_w), 1) // die;
            POSIX::dup2(fileno($err_w), 2) // die;
            POSIX::close($_) for _open_descriptors_above_2();
            %ENV = %env;
            exec { $argv[0] } @argv;
        };
        POSIX::_exit(127);
    }

    close($null);
    close($out_w);
    close($err_w);
    return ($pid, $out, $err);
}

# _open_descriptors_above_2 -- the child's open descriptors above 2, from
# /proc/self/fd (Linux) or /dev/fd (macOS, BSD); without either, every
# number up to the descriptor limit (at most 65536).
sub _open_descriptors_above_2 {
    for my $dir ('/proc/self/fd', '/dev/fd') {
        next unless opendir(my $dh, $dir);
        my @fds = grep { /\A[0-9]+\z/ && $_ > 2 } readdir($dh);
        closedir($dh);
        return @fds;
    }
    my $max = POSIX::sysconf(POSIX::_SC_OPEN_MAX()) || 1024;
    $max = 65536 if $max > 65536;
    return 3 .. $max - 1;
}

sub _failure {
    my ($reason) = @_;
    return { stdout => '', stderr => $reason, ok => 0, timed_out => 0 };
}

# _capture_files -- the same contract as _capture, for platforms where a
# pipe cannot be select()ed. Git writes to two temporary files; the build
# tool polls for its exit and reads the files once it is gone.
#
#   start ──► waitpid(WNOHANG) every few ms ──► exited ──► read both files
#                  │
#                  └── deadline passed ──► KILL, reap ──► timed_out
sub _capture_files {
    my ($env, $argv, $timeout) = @_;
    my $out = File::Temp->new();
    my $err = File::Temp->new();
    binmode($out);
    binmode($err);
    open(my $null, '<', File::Spec->devnull())
        or return _failure(sprintf($MESSAGE{no_null_device}, $!));

    my $pid = eval {
        local %ENV = %{$env};
        open3('<&' . fileno($null), '>&' . fileno($out), '>&' . fileno($err), @{$argv});
    };
    my $why = $@;
    close($null);
    return _failure(sprintf($MESSAGE{start_failed}, $why || 'unknown error'))
        unless $pid;

    my $deadline = Time::HiRes::time() + $timeout;
    my ($status, $timed_out) = (-1, 0);
    my $nap = 0.001;
    while (1) {
        my $done = waitpid($pid, POSIX::WNOHANG());
        if ($done == $pid || $done == -1) {
            $status = $done == $pid ? $? : -1;
            last;
        }
        if (Time::HiRes::time() >= $deadline) {
            $timed_out = 1;
            kill 'KILL', $pid;
            # Reap with a bound too: if the kill failed, a blocking wait
            # would outlive the deadline it is enforcing.
            my $reap_by = Time::HiRes::time() + 2;
            while (waitpid($pid, POSIX::WNOHANG()) == 0
                && Time::HiRes::time() < $reap_by) {
                Time::HiRes::sleep(0.02);
            }
            last;
        }
        Time::HiRes::sleep($nap);
        $nap = $nap * 2 > 0.02 ? 0.02 : $nap * 2;
    }

    # A read that fails must not look like "git printed nothing": an empty
    # change list with ok=1 would build less, so any I/O error is a failure.
    my %text;
    for my $pair ([out => $out], [err => $err]) {
        my ($name, $fh) = @{$pair};
        seek($fh, 0, 0) or return _failure(sprintf($MESSAGE{unreadable}, $!));
        local $/;
        $! = 0;
        my $bytes = <$fh>;
        return _failure(sprintf($MESSAGE{unreadable}, $!))
            if !defined $bytes && ($! || !eof($fh));
        $text{$name} = defined $bytes ? $bytes : '';
        # A slurp that hits an error part-way returns what it got, so the
        # byte count must match the file's size as well.
        my $size = -s $fh;
        return _failure(sprintf($MESSAGE{unreadable}, 'short read'))
            if defined $size && length($text{$name}) != $size;
        close($fh) or return _failure(sprintf($MESSAGE{unreadable}, $!));
    }
    return {
        stdout    => $text{out},
        stderr    => $text{err},
        ok        => (!$timed_out && $status == 0) ? 1 : 0,
        timed_out => $timed_out,
    };
}

# _capture -- start git with the hardening, give it the null device as
# standard input, read both pipes as raw bytes, and kill it if the deadline
# passes.
#
#   pipes open ──► read whatever is ready ──► both closed ──► reap ──► ok?
#        │                                          ▲
#        └── deadline passed ──► KILL, reap ────────┘ (timed_out)
#
# The read stops at the deadline even if a grandchild still holds a pipe
# open, so no process can make the build tool wait longer than that.
sub _capture {
    my ($cwd, $subcommand, $args, $timeout, $capture) = @_;
    $timeout = $DEFAULT_TIMEOUT unless defined $timeout;

    $capture = $DEFAULT_CAPTURE unless defined $capture;
    die "capture must be 'files' or 'pipes'\n"
        unless $capture eq 'files' || $capture eq 'pipes';
    my $git = resolve_git($cwd);
    my %env = git_env($cwd);
    return _failure($MESSAGE{no_git}) unless defined $git && %env;
    my @argv = ($git, '-C', $cwd, git_args($subcommand, @{$args}));
    return _capture_files(\%env, \@argv, $timeout) if $capture eq 'files';
    my ($pid, $out, $err) = eval { _spawn(\%env, @argv) };
    return _failure(sprintf($MESSAGE{start_failed}, $@ || 'unknown error'))
        unless $pid;

    binmode($out);
    binmode($err);
    my %buffer = (out => '', err => '');
    my %name_of = (fileno($out) => 'out', fileno($err) => 'err');
    my $select = IO::Select->new($out, $err);
    my $deadline = Time::HiRes::time() + $timeout;
    my $timed_out = 0;

    while ($select->count) {
        my $left = $deadline - Time::HiRes::time();
        if ($left <= 0) {
            $timed_out = 1;
            last;
        }
        for my $fh ($select->can_read($left)) {
            my $got = sysread($fh, my $chunk, 65536);
            if ($got) {
                $buffer{ $name_of{ fileno($fh) } } .= $chunk;
            } else {
                $select->remove($fh);
            }
        }
    }

    if ($timed_out) {
        kill 'KILL', $pid;
    }
    waitpid($pid, 0);
    my $status = $?;
    close($out);
    close($err);

    return {
        stdout    => $buffer{out},
        stderr    => $buffer{err},
        ok        => (!$timed_out && $status == 0) ? 1 : 0,
        timed_out => $timed_out,
    };
}

1;

__END__

=head1 NAME

CodingAdventures::BuildTool::GitExec - the build tool's hardened git runner

=head1 SYNOPSIS

  use CodingAdventures::BuildTool::GitExec ();

  my $result = CodingAdventures::BuildTool::GitExec::diff_commits(
      $root, 'origin/main', 'HEAD',
      options => ['--no-renames', '--name-only', '-z'],
  );
  print $result->{stdout} if $result->{ok};

=head1 DESCRIPTION

Every git command the build tool runs goes through this module. It adds
arguments and environment variables that stop a repository's own
configuration from making git run a program, fetch, or read the working
tree, and it puts a deadline on every call.

=cut
