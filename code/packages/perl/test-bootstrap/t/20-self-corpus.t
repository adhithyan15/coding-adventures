use strict;
use warnings;
use Test::More;
use Config;
use File::Spec ();
use FindBin;
use lib "$FindBin::Bin/lib";
use TBHelper qw(repo_root read_file);

use CodingAdventures::TestBootstrap;

sub run_capture {
    my ( $suite, $opts ) = @_;
    my $buf = '';
    open my $fh, '>:raw', \$buf or die $!;
    my $sum = $suite->run( $opts, $fh );
    close $fh;
    return ( $buf, $sum );
}

subtest '85-case self-corpus passes honestly and fails exact expected-fail core cases under sabotage' => sub {
    my $raw     = read_file( repo_root() . '/code/specs/fixtures/test-bootstrap-v1/cases.tfv' );
    my $records = CodingAdventures::TestBootstrap::Tfv::parse_file($raw);
    is( scalar(@$records), 85, '85 records loaded' );

    my %expected_sabotage_fails;
    my $core_total = 0;
    for my $r (@$records) {
        my $op = $r->field('op')->value;
        if ( $op eq 'deep_equal' || $op eq 'error_is' ) {
            $core_total++;
            if ( $r->field('verdict')->value eq 'fail' ) {
                $expected_sabotage_fails{ $r->id } = 1;
            }
        }
    }
    cmp_ok( scalar( keys %expected_sabotage_fails ), '>=', 10, 'corpus carries >= 10 fail cases' );
    cmp_ok( $core_total, '>', scalar( keys %expected_sabotage_fails ), 'and real pass cases' );

    my $suite = CodingAdventures::TestBootstrap::SelfCorpus::build_self_corpus_suite($records);
    my ( $honest_tap, $honest_sum ) = run_capture( $suite, CodingAdventures::TestBootstrap::Harness::Options->new() );
    is( $honest_sum->exit_code, 0, 'honest run exits 0' );
    is( $honest_sum->passed, 85, '85 passed' );
    is( $honest_sum->failed, 0, '0 failed' );

    my $sab_opts = CodingAdventures::TestBootstrap::Harness::Options->new( { seed => 0, sabotage => 1 } );
    my ( $sab_tap, $sab_sum ) = run_capture( $suite, $sab_opts );
    is( $sab_sum->exit_code, 1, 'sabotaged run exits 1' );

    my %actual_fails;
    for my $line ( split /\n/, $sab_tap ) {
        if ( $line =~ /\Anot ok \d+ - (.+)\z/ ) {
            $actual_fails{$1} = 1;
        }
    }
    is_deeply( \%actual_fails, \%expected_sabotage_fails, 'sabotaged not-ok set equals expected-fail core cases' );
    my $mismatch_count = () = $sab_tap =~ /  failure_id: "corpus-mismatch"\n/g;
    is( $mismatch_count, scalar( keys %expected_sabotage_fails ), 'every sabotage failure is corpus-mismatch' );
};

subtest 'corpus-malformed and corpus-mismatch branches across all ops' => sub {
    my @bad_records = (
        "tfv 1\nr1 R1 Kop S646565705f657175616c\n",
        "tfv 1\nr1 R3 Kop S646565705f657175616c Kactual I1 Kexpected I1\n",
        "tfv 1\nr1 R4 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict S626164\n",
        "tfv 1\nr1 R3 Kop S6572726f725f6973 Kraised I1 Kexpected S41\n",
        "tfv 1\nr1 R1 Kop S756e6b6e6f776e\n",
        "tfv 1\nr1 R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 T\n",
        "tfv 1\nr1 R4 Kop S73687566666c65 Kseed I0 Kids L1 I1 Korder L0\n",
        "tfv 1\nr1 R3 Kop S6661696c7572655f69645f76616c6964 Kinput I1 Kvalid T\n",
        "tfv 1\nr1 R3 Kop S666e7631613634 Kinput S61 Khash I0\n",
        "tfv 1\nr1 R3 Kop S6661696c7572655f69645f76616c6964 Kinput S70616e6963 Kvalid I1\n",
        "tfv 1\nr1 R4 Kop S73687566666c65 Kseed I0 Kids I1 Korder L0\n",
    );
    for my $doc (@bad_records) {
        my $recs = CodingAdventures::TestBootstrap::Tfv::parse_file($doc);
        my $s    = CodingAdventures::TestBootstrap::SelfCorpus::build_self_corpus_suite($recs);
        my ( $tap, $sum ) = run_capture($s);
        is( $sum->failed, 1, 'malformed record fails' );
        like( $tap, qr/  failure_id: "corpus-malformed"\n/, 'reports corpus-malformed' );
    }

    my @mismatch_records = (
        "tfv 1\nr1 R3 Kop S6661696c7572655f69645f76616c6964 Kinput S70616e6963 Kvalid F\n",
        "tfv 1\nr1 R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 I0\n",
        "tfv 1\nr1 R3 Kop S666e7631613634 Kinput X Khash I0\n",
        "tfv 1\nr1 R4 Kop S73687566666c65 Kseed I0 Kids L1 S61 Korder L1 S62\n",
        "tfv 1\nr1 R4 Kop S7375625f73656564 Kseed I0 Ktest_id S61 Ksub_seed I0\n",
        "tfv 1\nr1 R2 Kop S7466765f72656a656374 Ktext S74667620310a\n",
    );
    for my $doc (@mismatch_records) {
        my $recs = CodingAdventures::TestBootstrap::Tfv::parse_file($doc);
        my $s    = CodingAdventures::TestBootstrap::SelfCorpus::build_self_corpus_suite($recs);
        my ( $tap, $sum ) = run_capture($s);
        is( $sum->failed, 1, 'mismatch record fails' );
        like( $tap, qr/  failure_id: "corpus-mismatch"\n/, 'reports corpus-mismatch' );
    }
};

subtest 'standalone bin/self_corpus_runner.pl CLI subprocess' => sub {
    my $runner = File::Spec->catfile( $FindBin::Bin, File::Spec->updir, 'bin', 'self_corpus_runner.pl' );
    ok( -f $runner, 'bin/self_corpus_runner.pl exists' );
    my $lib = File::Spec->catdir( $FindBin::Bin, File::Spec->updir, 'lib' );
    my $perl = $^X;

    my $run_cli = sub {
        my (@args) = @_;
        open my $pid_fh, '-|', $perl, "-I$lib", $runner, @args or die "spawn failed: $!";
        binmode( $pid_fh, ':raw' );
        local $/;
        my $out = <$pid_fh>;
        close $pid_fh;
        my $exit = $? >> 8;
        return ( $exit, $out );
    };

    my ( $rc0, $out0 ) = $run_cli->();
    is( $rc0, 0, 'CLI exits 0' );
    like( $out0, qr/^TAP version 14\n# tf-lane: perl\n# tf-seed: 0\n1\.\.85\n/s, 'CLI header and plan 1..85' );

    my ( $rc42, $out42 ) = $run_cli->( '--seed', '42', '--nocapture' );
    is( $rc42, 0, 'CLI --seed 42 exits 0' );
    like( $out42, qr/# tf-seed: 42\n/, 'CLI records seed 42' );

    my ( $rc_sab, $out_sab ) = $run_cli->( '--sabotage', 'always-pass' );
    is( $rc_sab, 1, 'CLI --sabotage always-pass exits 1' );
    like( $out_sab, qr/^not ok \d+ - /m, 'CLI sabotage emits not ok' );

    my ( $rc_bad, $out_bad ) = $run_cli->('--bogus');
    is( $rc_bad, 2, 'CLI --bogus exits 2' );
    is( $out_bad, '', 'CLI --bogus writes empty stdout' );
};

done_testing;
