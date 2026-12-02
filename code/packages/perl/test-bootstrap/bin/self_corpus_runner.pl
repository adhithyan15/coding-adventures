#!/usr/bin/env perl
# Standalone CLI runner replaying `code/specs/fixtures/test-bootstrap-v1/cases.tfv`.
#
# Supports `--seed <u64>`, `--sabotage always-pass` (for `warrant_negctl.py`),
# and `--nocapture`.

use strict;
use warnings;

use Cwd ();
use File::Spec ();
use FindBin ();
use lib File::Spec->catdir( $FindBin::Bin, File::Spec->updir, 'lib' );

use CodingAdventures::TestBootstrap::Harness    ();
use CodingAdventures::TestBootstrap::SelfCorpus ();
use CodingAdventures::TestBootstrap::Tfv        ();

binmode( STDOUT, ':raw' );
binmode( STDERR, ':raw' );

sub _resolve_corpus_path {
    my $rel = File::Spec->catfile( '..', '..', '..', 'specs', 'fixtures', 'test-bootstrap-v1', 'cases.tfv' );
    return $rel if -f $rel;
    my $from_bin = File::Spec->catfile( $FindBin::Bin, '..', $rel );
    return $from_bin if -f $from_bin;
    my $dir = Cwd::abs_path($FindBin::Bin);
    while ( defined $dir ) {
        my $cand = File::Spec->catfile( $dir, 'code', 'specs', 'fixtures', 'test-bootstrap-v1', 'cases.tfv' );
        return $cand if -f $cand;
        my $up = Cwd::abs_path( File::Spec->catdir( $dir, File::Spec->updir ) );
        last if !defined $up || $up eq $dir;
        $dir = $up;
    }
    return $from_bin;
}

my $corpus_path = _resolve_corpus_path();
if ( !-f $corpus_path ) {
    print STDERR "self_corpus_runner: missing $corpus_path\n";
    exit 1;
}

open my $fh, '<:raw', $corpus_path or do {
    print STDERR "self_corpus_runner: cannot read $corpus_path: $!\n";
    exit 1;
};
local $/;
my $raw = <$fh>;
close $fh;

my $records = eval { CodingAdventures::TestBootstrap::Tfv::parse_file($raw) };
if ( !$records ) {
    print STDERR "self_corpus_runner: $@\n";
    exit 1;
}

my $suite = CodingAdventures::TestBootstrap::SelfCorpus::build_self_corpus_suite($records);
exit CodingAdventures::TestBootstrap::Harness::run_main( $suite, \@ARGV );
