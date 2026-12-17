package CodingAdventures::BuildTool::CIWorkflow;

use strict;
use warnings;
use CodingAdventures::BuildTool::GitExec ();

our $CI_WORKFLOW_PATH = '.github/workflows/ci.yml';

# The deadline, in seconds, for each git command that reads the ci.yml patch.
our $DIFF_TIMEOUT_SECONDS = 30;

my %TOOLCHAIN_MARKERS = (
    python => [
        'needs_python', 'setup-python', 'python-version', 'setup-uv',
        'python --version', 'uv --version', 'pytest',
        'set up python', 'install uv',
    ],
    ruby => [
        'needs_ruby', 'setup-ruby', 'ruby-version', 'bundler',
        'gem install bundler', 'ruby --version', 'bundle --version',
        'set up ruby', 'install bundler',
    ],
    go => [
        'needs_go', 'setup-go', 'go-version', 'go version', 'set up go',
    ],
    typescript => [
        'needs_typescript', 'setup-node', 'node-version', 'npm install -g jest',
        'node --version', 'npm --version', 'set up node',
    ],
    rust => [
        'needs_rust', 'rust-toolchain', 'cargo', 'rustc', 'tarpaulin',
        'wasm32-unknown-unknown', 'set up rust', 'install cargo-tarpaulin',
    ],
    elixir => [
        'needs_elixir', 'setup-beam', 'elixir-version', 'otp-version',
        'elixir --version', 'mix --version', 'set up elixir',
    ],
    lua => [
        'needs_lua', 'gh-actions-lua', 'gh-actions-luarocks', 'luarocks',
        'lua -v', 'msvc', 'set up lua', 'set up luarocks',
    ],
    perl => [
        'needs_perl', 'cpanm', 'perl --version', 'install cpanm',
    ],
    haskell => [
        'needs_haskell', 'haskell-actions/setup', 'ghc-version', 'cabal-version',
        'ghc --version', 'cabal --version', 'set up haskell',
    ],
    java => [
        'needs_java', 'setup-java', 'java-version', 'java --version',
        'temurin', 'set up jdk', 'set up gradle', 'setup-gradle',
        'disable long-lived gradle services',
        'gradle_opts', 'org.gradle.daemon', 'org.gradle.vfs.watch',
    ],
    kotlin => [
        'needs_kotlin', 'setup-java', 'java-version',
        'temurin', 'set up jdk', 'set up gradle', 'setup-gradle',
        'disable long-lived gradle services',
        'gradle_opts', 'org.gradle.daemon', 'org.gradle.vfs.watch',
    ],
    dotnet => [
        'needs_dotnet', 'setup-dotnet', 'dotnet-version', 'dotnet --version',
        'set up .net',
    ],
);

my @UNSAFE_MARKERS = (
    './build-tool',
    'build-tool.exe',
    '-detect-languages',
    '-emit-plan',
    '-force',
    '-plan-file',
    '-validate-build-files',
    'actions/checkout',
    'build-plan',
    'cancel-in-progress:',
    'concurrency:',
    'diff-base',
    'download-artifact',
    'event_name',
    'fetch-depth',
    'git fetch origin main',
    'git_ref',
    'is_main',
    'matrix:',
    'permissions:',
    'pr_base_ref',
    'pull_request:',
    'push:',
    'runs-on:',
    'strategy:',
    'upload-artifact',
);

sub ci_workflow_path {
    return $CI_WORKFLOW_PATH;
}

# analyze_changes -- Read the current ci.yml patch and classify it.
#
# The caller asks only when ci.yml is in the change list, so an answer with
# no lines to classify cannot be right. When git cannot produce the patch (a
# blob missing from a partial clone, which the hardened git never fetches; a
# timeout; a file header with no hunk), or produces an empty one, the answer
# is the most conservative one this module has: a full rebuild, with every
# toolchain. An unreadable patch must never read as "no toolchain changed",
# nor as a toolchain-only edit, since the edit it hides may change shared CI
# behaviour.
sub analyze_changes {
    my ($root, $diff_base) = @_;
    my $patch = _file_diff($root, $diff_base, $CI_WORKFLOW_PATH);
    return unreadable_change() unless defined $patch && $patch ne q{};
    return analyze_patch($patch);
}

# unreadable_change -- The answer when the ci.yml patch cannot be read.
sub unreadable_change {
    return {
        toolchains            => { map { $_ => 1 } keys %TOOLCHAIN_MARKERS },
        requires_full_rebuild => 1,
    };
}

sub analyze_patch {
    my ($patch) = @_;
    my %toolchains;
    my @hunk;

    # A file header runs from "diff --git" to the first "@@". Only its lines
    # are skipped: inside a hunk, a removed line "-- x" reads "--- x" and an
    # added line "++ x" reads "+++ x", and those are changes to classify.
    my $in_header = 0;
    for my $line (split /\n/, $patch // q{}) {
        if ($line =~ /^diff --git /) {
            $in_header = 1;
            next;
        }
        if ($line =~ /^@@/) {
            $in_header = 0;
            my ($hunk_toolchains, $unsafe) = _classify_hunk(\@hunk);
            return { toolchains => {}, requires_full_rebuild => 1 } if $unsafe;
            %toolchains = (%toolchains, %{$hunk_toolchains});
            @hunk = ();
            next;
        }

        next if $in_header;
        push @hunk, $line;
    }

    my ($hunk_toolchains, $unsafe) = _classify_hunk(\@hunk);
    return { toolchains => {}, requires_full_rebuild => 1 } if $unsafe;
    %toolchains = (%toolchains, %{$hunk_toolchains});

    return {
        toolchains => \%toolchains,
        requires_full_rebuild => 0,
    };
}

sub sorted_toolchains {
    my ($toolchains) = @_;
    return sort keys %{ $toolchains || {} };
}

sub _classify_hunk {
    my ($lines) = @_;
    my %hunk_toolchains;
    my %changed_toolchains;
    my @changed_lines;

    for my $line (@{$lines || []}) {
        next if $line eq q{} || !_is_diff_line($line);

        my $content = substr($line, 1);
        $content =~ s/^\s+|\s+$//g;

        %hunk_toolchains = (%hunk_toolchains, %{ _detect_toolchains($content) });

        next if !_is_changed_line($line);
        next if $content eq q{} || $content =~ /^#/;

        push @changed_lines, $content;
        %changed_toolchains = (%changed_toolchains, %{ _detect_toolchains($content) });
    }

    return ({}, 0) if !@changed_lines;

    my $resolved_toolchains;
    if (!%changed_toolchains) {
        return ({}, 1) if scalar(keys %hunk_toolchains) != 1;
        $resolved_toolchains = { %hunk_toolchains };
    } else {
        $resolved_toolchains = { %changed_toolchains };
    }

    for my $content (@changed_lines) {
        return ({}, 1) if _touches_shared_ci_behavior($content);
        next if scalar(keys %{ _detect_toolchains($content) }) > 0;
        next if _is_toolchain_scoped_structural_line($content);
        return ({}, 1);
    }

    return ($resolved_toolchains, 0);
}

sub _detect_toolchains {
    my ($content) = @_;
    my $normalized = lc($content // q{});
    my %found;

    for my $toolchain (keys %TOOLCHAIN_MARKERS) {
        for my $marker (@{ $TOOLCHAIN_MARKERS{$toolchain} }) {
            if (index($normalized, $marker) >= 0) {
                $found{$toolchain} = 1;
                last;
            }
        }
    }

    return \%found;
}

sub _touches_shared_ci_behavior {
    my ($content) = @_;
    my $normalized = lc($content // q{});

    for my $marker (@UNSAFE_MARKERS) {
        return 1 if index($normalized, $marker) >= 0;
    }

    return 0;
}

sub _is_toolchain_scoped_structural_line {
    my ($content) = @_;

    for my $prefix (
        'if:',
        'run:',
        'shell:',
        'with:',
        'env:',
        '{',
        '}',
        'else',
        'fi',
        'then',
        'printf ',
        'echo ',
        'curl ',
        'powershell ',
        'call ',
        'cd ',
    ) {
        return 1 if index($content, $prefix) == 0;
    }

    return 0;
}

sub _is_diff_line {
    my ($line) = @_;
    return index($line, ' ') == 0 || _is_changed_line($line);
}

sub _is_changed_line {
    my ($line) = @_;
    return index($line, '+') == 0 || index($line, '-') == 0;
}

# _file_diff -- One file's zero-context patch since diff_base, or undef.
#
# The merge base is tried first and the two tips second. undef means git
# gave no usable answer, which callers must not read as "no change". A
# timed-out step is not retried.
sub _file_diff {
    my ($root, $diff_base, $relative_path) = @_;

    for my $merge_base (1, 0) {
        my $result = CodingAdventures::BuildTool::GitExec::diff_commits(
            $root, $diff_base, 'HEAD',
            options    => ['--unified=0'],
            paths      => [$relative_path],
            merge_base => $merge_base,
            timeout    => $DIFF_TIMEOUT_SECONDS,
        );
        return undef if $result->{timed_out};
        next unless $result->{ok};
        return _is_readable_patch($result->{stdout}) ? $result->{stdout} : undef;
    }

    return undef;
}

# _is_readable_patch -- Whether a patch is empty or carries hunks this module
# can read.
#
# A file header (`diff --git`) with no `@@` hunk means git described the
# change some other way, for example "Binary files ... differ" or a mode
# change. Classifying that as "no changed lines" would select no toolchain
# for a real edit, so it counts as unreadable.
#
#   ""                                      -> 1  (no change)
#   "diff --git a/x b/x\n...@@ -1 +1 @@\n"  -> 1
#   "diff --git a/x b/x\nBinary files ..."  -> 0
sub _is_readable_patch {
    my ($patch) = @_;
    return 1 if $patch eq q{};
    return index($patch, "\n@@ ") >= 0 || index($patch, '@@ ') == 0 ? 1 : 0;
}

1;
