use strict;
use warnings;
no warnings q(portable);
use Test::More;
use Math::BigInt;
use FindBin;
use lib "$FindBin::Bin/lib";

use CodingAdventures::TestBootstrap;

my $Verdict = 'CodingAdventures::TestBootstrap::Verdict';
my $Harness = 'CodingAdventures::TestBootstrap::Harness';
my $Prng    = 'CodingAdventures::TestBootstrap::Prng';
my $Tfv     = 'CodingAdventures::TestBootstrap::Tfv';

sub run_suite {
    my ( $suite, $opts ) = @_;
    my ( $out_buf, $err_buf ) = ( '', '' );
    open my $out_fh, '>:raw', \$out_buf or die $!;
    open my $err_fh, '>:raw', \$err_buf or die $!;
    my $summary = $suite->run( $opts, $out_fh, $err_fh );
    close $out_fh;
    close $err_fh;
    return ( $out_buf, $summary, $err_buf );
}

subtest 'bounded_strict and shuffle_order (TF01 5.1, 5.2, 8.5)' => sub {
    my $rng = CodingAdventures::TestBootstrap::Prng::new(0);
    is( CodingAdventures::TestBootstrap::Prng::bounded_strict( $rng, 1 ), 0, 'bounded_strict(1)' );
    my $v32 = CodingAdventures::TestBootstrap::Prng::bounded_strict( $rng, 4_294_967_296 );
    ok( $v32 >= 0 && $v32 < 4_294_967_296, 'bounded_strict(2^32)' );
    ok( !eval { CodingAdventures::TestBootstrap::Prng::bounded_strict( $rng, 0 ); 1 }, 'bounded_strict(0) dies' );
    ok( !eval { CodingAdventures::TestBootstrap::Prng::bounded_strict( $rng, 4_294_967_297 ); 1 }, 'bounded_strict(2^32+1) dies' );

    is_deeply( CodingAdventures::TestBootstrap::Prng::shuffle_order( 0, [] ), [], 'empty shuffle' );
    is_deeply( CodingAdventures::TestBootstrap::Prng::shuffle_order( 0, ['only'] ), ['only'], 'singleton shuffle' );
    my @orig = qw(zeta alpha mu beta);
    my $shuf = CodingAdventures::TestBootstrap::Prng::shuffle_order( 7, \@orig );
    is_deeply( \@orig, [qw(zeta alpha mu beta)], 'input array not mutated' );
    is_deeply( $shuf, [qw(beta mu alpha zeta)], 'seed 7 shuffle matches corpus' );
};

subtest 'parse_args accepts documented forms and rejects everything else' => sub {
    my $o0 = CodingAdventures::TestBootstrap::Harness::parse_args( [] );
    is( $o0->seed, 0, 'default seed 0' );
    is( $o0->sabotage, 0, 'default sabotage off' );

    my $o1 = CodingAdventures::TestBootstrap::Harness::parse_args( [ '--seed', '007', '--nocapture' ] );
    is( $o1->seed, 7, 'leading zeros accepted' );

    my $o2 = CodingAdventures::TestBootstrap::Harness::parse_args( [ '--seed', '00000000000000000000' ] );
    is( $o2->seed, 0, '20 zeros accepted' );

    my $o3 = CodingAdventures::TestBootstrap::Harness::parse_args( [ '--seed', '1', '--seed', '18446744073709551615', '--sabotage', 'always-pass' ] );
    is( CodingAdventures::TestBootstrap::Int::tostring( $o3->seed ), '18446744073709551615', 'last --seed wins and u64 max accepted' );
    is( $o3->sabotage, 1, 'sabotage enabled' );

    for my $bad (
        ['--bogus'],
        ['--seed'],
        ['--seed', 'x'],
        ['--seed', '-1'],
        ['--seed', '+1'],
        ['--seed', '1 '],
        ['--seed', "\x{0661}"],
        ['--seed', '18446744073709551616'],
        ['--seed', '999999999999999999999'],
        ['--SEED', '1'],
        ['--seed=1'],
        ['--sabotage'],
        ['--sabotage', 'never-pass'],
        ['--sabotage', 'ALWAYS-PASS'],
        ['positional'],
      )
    {
        my $ok = eval { CodingAdventures::TestBootstrap::Harness::parse_args($bad); 1 };
        my $err = $@;
        my $label = CodingAdventures::TestBootstrap::Harness::yaml_quote( join( ' ', @$bad ) );
        ok( !$ok, "rejected args: $label" );
        isa_ok( $err, 'CodingAdventures::TestBootstrap::Harness::UsageError', 'UsageError' );
    }
};

subtest 'TAP golden bytes, empty suite, vacuous pass, summary math' => sub {
    my $empty = CodingAdventures::TestBootstrap::Harness::Suite->new();
    my ( $etap, $esum ) = run_suite($empty);
    is( $esum->exit_code, 0, 'empty suite exits 0' );
    like( $etap, qr/\n1\.\.0\n/, 'empty plan 1..0 visible' );

    my $s = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $s->add( 'a', sub {
        my ($ctx) = @_;
        ok( defined $ctx->seed && !$ctx->sabotage, 'ctx seed and sabotage accessors' );
        return $ctx->deep_equal( CodingAdventures::TestBootstrap::Tfv::Bool->new(1), CodingAdventures::TestBootstrap::Tfv::Bool->new(1) );
    } );
    $s->add( 'b', sub { $_[0]->error_is( undef, 'E' ) } );
    my ( $tap, $sum ) = run_suite($s);
    is( scalar( @{ $sum->outcomes } ), 2, 'outcomes accessor' );
    ok( $sum->outcomes->[0]->passed && $sum->outcomes->[0]->id eq 'a' && $sum->outcomes->[0]->verdict->is_pass, 'Outcome accessors' );
    is(
        $tap,
        "TAP version 14\n# tf-lane: perl\n# tf-seed: 0\n1..2\nok 1 - a\nnot ok 2 - b\n  ---\n  failure_id: \"no-error\"\n  message: \"expected error \\\"E\\\", none raised\"\n  ...\n",
        'golden TAP v14 output',
    );
    is( $sum->passed, 1, '1 passed' );
    is( $sum->failed, 1, '1 failed' );
    is( $sum->exit_code, 1, 'exit_code 1' );

    # Summary adds up across combinations
    for my $np ( 0 .. 2 ) {
        for my $nf ( 0 .. 2 ) {
            my $mix = CodingAdventures::TestBootstrap::Harness::Suite->new();
            $mix->add( "p$_", sub { CodingAdventures::TestBootstrap::Verdict::pass() } ) for 1 .. $np;
            $mix->add( "f$_", sub { $_[0]->error_is( undef, 'E' ) } ) for 1 .. $nf;
            my ( $mtap, $msum ) = run_suite($mix);
            is( $msum->passed, $np, "np=$np nf=$nf passed" );
            is( $msum->failed, $nf, "np=$np nf=$nf failed" );
            is( $msum->total, $np + $nf, 'total matches' );
            is( $msum->exit_code, $nf > 0 ? 1 : 0, 'exit_code' );
        }
    }
};

subtest 'panic, non-Verdict, and non-local exit containment without leaking text' => sub {
    my $s = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $s->add( 'p/str',      sub { die "secret-str-input\n" } );
    $s->add( 'p/obj',      sub { die bless { secret => 1 }, 'SecretErr' } );
    $s->add( 'p/undef',    sub { no warnings 'uninitialized'; die undef } );
    $s->add( 'p/nonverdict', sub { return 'not-a-verdict' } );
    $s->add( 'p/after',    sub { $_[0]->deep_equal( CodingAdventures::TestBootstrap::Tfv::Null->new, CodingAdventures::TestBootstrap::Tfv::Null->new ); die "late-secret\n" } );
    $s->add( 'p/nested',   sub { eval { die "inner" }; die "outer-secret\n" } );
    $s->add( 'z/ok',       sub { CodingAdventures::TestBootstrap::Verdict::pass() } );

    # Also test non-local `last` escape
    $s->add( 'p/escape',   sub { OUTER_SKIP: { last; } } );

    my ( $tap, $sum, $err ) = run_suite($s);
    is( $sum->passed, 1, '1 passed' );
    is( $sum->failed, 7, 'all 7 panics/escapes failed' );
    is( $sum->exit_code, 1, 'exit code 1' );
    my $panic_count = () = $tap =~ /  failure_id: "panic"\n/g;
    is( $panic_count, 7, 'all 7 have failure_id: "panic"' );
    for my $secret (qw(secret-str-input SecretErr late-secret outer-secret)) {
        ok( index( $tap, $secret ) < 0, "did not leak $secret into TAP" );
    }
    like( $err, qr/panicked/, 'stderr recorded panic diagnostic' );
};

subtest 'registration bail-out and serialization-boundary invalid failure id bail-out' => sub {
    for my $bad_id ( '', 'a b', "a\nb", 'a#b', "x\x{e9}", undef ) {
        my $s = CodingAdventures::TestBootstrap::Harness::Suite->new();
        $s->add( $bad_id, sub { CodingAdventures::TestBootstrap::Verdict::pass() } );
        my ( $tap, $sum ) = run_suite($s);
        ok( $sum->bailed, 'bad id bailed' );
        is( $sum->exit_code, 1, 'exit code 1' );
        my @lines = split /\n/, $tap, -1;
        is( scalar(@lines), 5, 'exactly 4 lines + trailing empty' );
        like( $lines[3], qr/^Bail out! invalid test id /, 'Bail out line' );
        ok( $tap !~ /^(?:ok|not ok) /m, 'no test point lines' );
    }

    my $dup = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $dup->add( 'dup', sub { CodingAdventures::TestBootstrap::Verdict::pass() } );
    $dup->add( 'dup', sub { CodingAdventures::TestBootstrap::Verdict::pass() } );
    my ( $dtap, $dsum ) = run_suite($dup);
    ok( $dsum->bailed && $dtap =~ /Bail out! duplicate test id/, 'duplicate test id bails out' );

    my $bad_body = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $bad_body->add( 'bad_body', 'not-code' );
    my ( $bbtap, $bbsum ) = run_suite($bad_body);
    ok( $bbsum->bailed && $bbtap =~ /is not a CODE reference/, 'non-CODE body bails out' );

    # Serialization boundary invalid failure ID mid-suite retains prior counts and halts remaining tests
    my $mid_bad = CodingAdventures::TestBootstrap::Harness::Suite->new();
    my $c_ran = 0;
    $mid_bad->add( 'a', sub { CodingAdventures::TestBootstrap::Verdict::pass() } );
    $mid_bad->add( 'b', sub { CodingAdventures::TestBootstrap::Verdict::fail( 'made-up-id', 'secret-detail' ) } );
    $mid_bad->add( 'c', sub { $c_ran++; CodingAdventures::TestBootstrap::Verdict::pass() } );
    # Under seed 0, shuffle_order(0, ['a','b','c']) -> ['a', 'b', 'c']? Check actual order:
    # Let's pin order by asserting bailed and checking c did not run if b preceded c, or test 2-element suite ['a','b'] where seed 0 produces ['a','b'].
    my $two_bad = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $two_bad->add( 'a', sub { CodingAdventures::TestBootstrap::Verdict::pass() } );
    $two_bad->add( 'b', sub { CodingAdventures::TestBootstrap::Verdict::fail( 'made-up-id', 'secret-detail' ) } );
    my ( $ttap, $tsum ) = run_suite($two_bad);
    ok( $tsum->bailed, 'two-test mid-run invalid failure_id bailed' );
    is( $tsum->passed, 1, 'prior passing test count retained' );
    is( $tsum->failed, 0, 'malformed verdict not counted as failed' );
    like( $ttap, qr/\Q1..2\E\nok 1 - a\nBail out! invalid failure id\n\z/, 'prefix kept and halted at bail-out' );

    my $single_bad = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $single_bad->add( 'only', sub { CodingAdventures::TestBootstrap::Verdict::fail( 'made-up-id', 'secret-detail' ) } );
    my ( $btap, $bsum ) = run_suite($single_bad);
    ok( $bsum->bailed, 'unregistered failure_id bails out' );
    is( $bsum->passed, 0, '0 passed' );
    is( $bsum->failed, 0, 'malformed verdict not counted as failed' );
    ok( $btap =~ /\Q1..1\E\nBail out! invalid failure id\n\z/, 'exact bail-out message after plan' );
    ok( index( $btap, 'made-up-id' ) < 0 && index( $btap, 'secret-detail' ) < 0, 'offending id and message never printed' );
};

subtest 'yaml_quote keeps TAP line structure safe for U+0000..U+2FFF' => sub {
    my $ok_count = 0;
    for my $cp ( 0x0000 .. 0x2FFF ) {
        my $c = chr($cp);
        my $msg = "a${c}ok 1 - forged${c}b";
        my $q = CodingAdventures::TestBootstrap::Harness::yaml_quote($msg);
        if ( substr( $q, 0, 1 ) eq '"' && substr( $q, -1, 1 ) eq '"'
            && index( $q, "\n" ) < 0 && index( $q, "\r" ) < 0
            && index( $q, "\xE2\x80\xA8" ) < 0 && index( $q, "\xE2\x80\xA9" ) < 0 )
        {
            $ok_count++;
        }
    }
    is( $ok_count, 0x3000, 'all U+0000..U+2FFF scalars safely yaml_quoted' );
    # Non-UTF-8 raw bytes (covering all byte classes)
    my $raw_q = CodingAdventures::TestBootstrap::Harness::yaml_quote("\xFF\x00\x09\x0a\x0d\"\\abc");
    is( $raw_q, '"\\u00ff\\u0000\\t\\n\\r\\"\\\\abc"', 'non-UTF-8 raw bytes escaped safely' );
    # UTF-8 bytes input (unflagged valid UTF-8) with controls
    my $u8_q = CodingAdventures::TestBootstrap::Harness::yaml_quote("hi\xE2\x80\xA8\xC2\x85\"\\\t\r\n\x01");
    is( $u8_q, '"hi\\u2028\\u0085\\"\\\\\\t\\r\\n\\u0001"', 'valid UTF-8 bytes yaml_quoted' );
    # Flagged Perl UTF-8 string
    my $uflag = "ok\x{2603}\x{2029}\x{FEFF}";
    is( CodingAdventures::TestBootstrap::Harness::yaml_quote($uflag), "\"ok\xE2\x98\x83\\u2029\\ufeff\"", 'flagged UTF-8 string yaml_quoted' );
};

subtest 'sabotage mode and run_main error exits' => sub {
    my $s = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $s->add( 'fail_core', sub { $_[0]->deep_equal( CodingAdventures::TestBootstrap::Tfv::Null->new, CodingAdventures::TestBootstrap::Tfv::Bool->new(1) ) } );
    $s->add( 'fail_err',  sub { $_[0]->error_is( undef, 'E' ) } );
    my $sab_opts = CodingAdventures::TestBootstrap::Harness::Options->new( { seed => 0, sabotage => 1 } );
    my ( $stap, $ssum ) = run_suite( $s, $sab_opts );
    is( $ssum->exit_code, 0, 'sabotage turns core failures into pass' );

    # Panics and direct failures are NOT masked by sabotage
    my $s2 = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $s2->add( 'panic', sub { die "boom\n" } );
    $s2->add( 'direct', sub { CodingAdventures::TestBootstrap::Verdict::fail( 'corpus-mismatch', 'direct' ) } );
    my ( $s2tap, $s2sum ) = run_suite( $s2, $sab_opts );
    is( $s2sum->failed, 2, 'sabotage does not mask panic or direct fail' );

    # run_main exit codes: 2 for usage (beats failing suite, stdout stays empty), 0 for clean, 1 for fail / I/O error
    my ( $out, $err ) = ( '', '' );
    open my $ofh, '>:raw', \$out or die $!;
    open my $efh, '>:raw', \$err or die $!;
    my $rc = CodingAdventures::TestBootstrap::Harness::run_main( $s, ['--bogus'], { out => $ofh, err => $efh } );
    is( $rc, 2, 'usage error exits 2 even on failing suite' );
    is( $out, '', 'stdout stays empty on usage error' );
    like( $err, qr/usage:/, 'stderr has usage' );

    {
        package FailingSink;
        sub TIEHANDLE { bless {}, shift }
        sub PRINT     { $! = 28; return 0 }
        sub flush     { $! = 28; return 0 }
    }
    tie *BAD_FH, 'FailingSink';
    my $err_io = '';
    open my $efh2, '>:raw', \$err_io or die $!;
    my $pass_suite = CodingAdventures::TestBootstrap::Harness::Suite->new();
    $pass_suite->add( 'ok', sub { CodingAdventures::TestBootstrap::Verdict::pass() } );
    my $rc_io = CodingAdventures::TestBootstrap::Harness::run_main( $pass_suite, [], { out => \*BAD_FH, err => $efh2 } );
    is( $rc_io, 1, 'unwritable output sink exits 1' );
    like( $err_io, qr/failed writing TAP output/, 'diagnostic printed on write failure' );

    my $err_closed = '';
    open my $efh3, '>:raw', \$err_closed or die $!;
    {
        local *STDOUT;
        close STDOUT;
        my $rc_closed = CodingAdventures::TestBootstrap::Harness::run_main( $pass_suite, [], { err => $efh3 } );
        is( $rc_closed, 1, 'closed STDOUT exits 1' );
    }
    like( $err_closed, qr/standard output is closed/, 'diagnostic printed for closed STDOUT' );
};

done_testing;
