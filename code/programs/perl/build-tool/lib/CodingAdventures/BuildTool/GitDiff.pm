package CodingAdventures::BuildTool::GitDiff;

# GitDiff.pm -- Git-Based Change Detection (Primary Build Mode)
# =============================================================
#
# Instead of rebuilding all packages on every run, the build tool computes
# which packages have changed since a base commit (usually origin/main).
# Only those packages — and their transitive dependents — need rebuilding.
#
# How it works:
#
#   1. Run `git diff --no-renames --name-only -z <base>...HEAD` to get changed
#      files.
#   2. Map each changed file to a package by finding its longest prefix
#      match among known package paths.
#   3. Use graph->affected_nodes() to find packages that depend on the
#      changed packages (transitively).
#   4. Return the union of directly changed and transitively affected.
#
# The three-dot diff (`base...HEAD`) uses the merge base, which is the
# correct comparison for PRs: it shows files changed since the branch
# diverged from main, not files different from the current main tip.
#
# If the three-dot diff fails (e.g., no common history), we fall back
# to the two-dot diff (`base..HEAD`). If that fails too, or git does not
# answer in time, there is no change list, and the answer is every package:
# a change list that cannot be read must never read as "nothing changed".
#
# Git runs only through GitExec.pm, which stops the repository's own config
# from making git run a program, fetch, or read the working tree.
#
# Perl advantages demonstrated here:
#   - qw() for flags list.
#   - Regex for path matching: `$path =~ /^\Q$pkg_path\E/`.
#   - \Q...\E escapes metacharacters in the path for safe regex use.

use strict;
use warnings;
use File::Spec ();
use CodingAdventures::BuildTool::CIWorkflow ();
use CodingAdventures::BuildTool::GitExec ();

our $VERSION = '0.01';

# The deadline, in seconds, for each git command that reads the change list.
our $DIFF_TIMEOUT_SECONDS = 30;

# new -- Constructor.
#
# Args:
#   root      => $path   -- Repository root directory.
#   diff_base => $ref    -- Git ref to diff against (default: "origin/main").
sub new {
    my ($class, %args) = @_;
    return bless {
        root      => $args{root}      // '.',
        diff_base => $args{diff_base} // 'origin/main',
    }, $class;
}

# change_list -- The files changed since diff_base, as an array reference,
# or undef when git gave no usable answer.
#
# Tries the three-dot diff first. If it fails (no common ancestor), falls
# back to the two-dot diff. A timed-out step is not retried: a git that
# blocks once will block again.
#
# Three arguments matter:
#
#   -z            Ends each path with a NUL byte and prints its bytes
#                 untouched. Without it git wraps any path holding non-ASCII
#                 bytes, `"`, `\` or a control character in quotes and
#                 C-escapes it. Such a string starts with a quote, matches no
#                 package prefix, and the package is silently skipped.
#   --no-renames  Lists a rename as its old path and its new path, so the
#                 package a file left is rebuilt as well as the one it joined.
#   --            Ends the revisions. GitExec::diff_commits always adds it
#                 and passes git two commit ids, so a committed file named
#                 like a revision cannot make git refuse to answer.
#
# Paths stay as bytes, the same form the filesystem walk that discovered the
# packages returns them in.
sub change_list {
    my ($self) = @_;
    for my $merge_base (1, 0) {
        my $result = CodingAdventures::BuildTool::GitExec::diff_commits(
            $self->{root}, $self->{diff_base}, 'HEAD',
            options    => [qw(--no-renames --name-only -z)],
            merge_base => $merge_base,
            timeout    => $DIFF_TIMEOUT_SECONDS,
        );
        return undef if $result->{timed_out};
        next unless $result->{ok};
        return parse_nul_paths_or_undef($result->{stdout});
    }
    return undef;
}

# changed_files -- The files changed since diff_base, as a list; empty when
# there is no change list. Never decide anything from it: an empty list
# here can mean "git gave no answer". Decisions use change_list.
sub changed_files {
    my ($self) = @_;
    my $files = $self->change_list();
    return $files ? @{$files} : ();
}

# parse_nul_paths -- Split NUL-terminated git output into paths.
#
#   "a/x.pm\0b/y.pm\0"  ->  ('a/x.pm', 'b/y.pm')
#   ""                  ->  ()              (nothing changed)
#   "a/x.pm\0b/y"       ->  ()              (cut short; see below)
#
# Nothing is trimmed: spaces and newlines are legal parts of a file name.
# Like changed_files, the empty list here can mean "cut short"; decisions use
# parse_nul_paths_or_undef.
sub parse_nul_paths {
    my ($output) = @_;
    my $paths = parse_nul_paths_or_undef($output);
    return $paths ? @{$paths} : ();
}

# parse_nul_paths_or_undef -- The same split, as an array reference, or
# undef when the output does not end in NUL. Such output was cut short, and
# a partial list would silently skip packages, so it counts as no answer.
sub parse_nul_paths_or_undef {
    my ($output) = @_;
    return [] if $output eq '';
    return undef unless $output =~ /\0\z/;
    return [ grep { $_ ne '' } split(/\0/, $output) ];
}

# affected_packages -- Return packages affected by the given changed files.
#
# Maps each changed file to its package (by path prefix), then uses the
# graph to find all transitively affected packages.
#
# @param \@packages -- All known packages.
# @param $graph     -- Dependency graph (CodingAdventures::BuildTool::Graph).
# @return list of package names that need rebuilding.
sub affected_packages {
    my ($self, $packages_ref, $graph) = @_;
    my $root = File::Spec->rel2abs($self->{root});

    my $files = $self->change_list();
    if (!$files) {
        print "Git diff: no change list from git -- rebuilding everything\n";
        return map { $_->{name} } @{$packages_ref};
    }
    my @changed_files = @{$files};
    return () unless @changed_files;

    if (grep { $_ eq CodingAdventures::BuildTool::CIWorkflow::ci_workflow_path() } @changed_files) {
        my $ci_change = CodingAdventures::BuildTool::CIWorkflow::analyze_changes(
            $self->{root},
            $self->{diff_base},
        );

        if ($ci_change->{requires_full_rebuild}) {
            print "Git diff: ci.yml changed in shared ways -- rebuilding everything\n";
            return map { $_->{name} } @{$packages_ref};
        }

        my @toolchains =
            CodingAdventures::BuildTool::CIWorkflow::sorted_toolchains($ci_change->{toolchains});
        if (@toolchains) {
            print "Git diff: ci.yml changed only toolchain-scoped setup for "
                . join(', ', @toolchains) . "\n";
        }
    }

    # Map changed files to packages.
    my %directly_affected;
    for my $file (@changed_files) {
        # Make the file path absolute for prefix matching.
        my $abs_file = File::Spec->catfile($root, $file);
        $abs_file =~ s{\\}{/}g;

        for my $pkg (@{$packages_ref}) {
            my $pkg_path = $pkg->{path};
            $pkg_path =~ s{\\}{/}g;
            # Use \Q...\E to escape any regex metacharacters in the path.
            # The path separator is a metacharacter on Windows.
            if ($abs_file =~ /^\Q$pkg_path\E(\/|$)/) {
                $directly_affected{ $pkg->{name} } = 1;
            }
        }
    }

    # Add transitively affected packages (packages that depend on the changed ones).
    my @roots = keys %directly_affected;
    my @all_affected = $graph->affected_nodes(\@roots);

    return @all_affected;
}

1;

__END__

=head1 NAME

CodingAdventures::BuildTool::GitDiff - Git-based change detection

=head1 SYNOPSIS

  use CodingAdventures::BuildTool::GitDiff;

  my $gd = CodingAdventures::BuildTool::GitDiff->new(
      root      => '/repo',
      diff_base => 'origin/main',
  );

  my @affected = $gd->affected_packages(\@packages, $graph);

=head1 DESCRIPTION

Uses C<git diff> to determine which files changed since C<diff_base>. Maps
changed files to their packages and follows the dependency graph to include
transitively affected packages.

=cut
