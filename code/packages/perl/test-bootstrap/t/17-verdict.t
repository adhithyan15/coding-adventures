use strict;
use warnings;
no warnings q(portable);
use Test::More;
use Math::BigInt;
use Scalar::Util ();
use FindBin;
use lib "$FindBin::Bin/lib";

use CodingAdventures::TestBootstrap;

my $Tfv     = 'CodingAdventures::TestBootstrap::Tfv';
my $Verdict = 'CodingAdventures::TestBootstrap::Verdict';
my $Values  = 'CodingAdventures::TestBootstrap::Values';
my $Canon   = 'CodingAdventures::TestBootstrap::Canon';

sub parse_val {
    my ($tok) = @_;
    my $recs = CodingAdventures::TestBootstrap::Tfv::parse_file("tfv 1\nr R1 Kv $tok\n");
    return $recs->[0]->field('v');
}

subtest 'IEEE-754 float64 bit helpers and canonical_f64' => sub {
    is( CodingAdventures::TestBootstrap::Verdict::double_to_f64_bits(0.0),  0x0000000000000000, '+0.0 bits' );
    is( CodingAdventures::TestBootstrap::Verdict::double_to_f64_bits(-0.0), 0x8000000000000000, '-0.0 bits' );
    is( CodingAdventures::TestBootstrap::Verdict::double_to_f64_bits(1.0),  0x3ff0000000000000, '1.0 bits' );
    is( CodingAdventures::TestBootstrap::Verdict::f64_bits_to_double(0x3ff0000000000000), 1.0, 'bits -> 1.0' );
    is( CodingAdventures::TestBootstrap::Verdict::canonical_f64(0x7ff0000000000001), 0x7ff8000000000000, 'signaling NaN canonicalizes' );
    is( CodingAdventures::TestBootstrap::Verdict::canonical_f64(0xfff123456789abcd), 0x7ff8000000000000, 'negative NaN payload canonicalizes' );
    is( CodingAdventures::TestBootstrap::Verdict::canonical_f64(0x7ff0000000000000), 0x7ff0000000000000, '+Inf unchanged' );
    is( CodingAdventures::TestBootstrap::Verdict::canonical_f64(0xfff0000000000000), 0xfff0000000000000, '-Inf unchanged' );
    is( CodingAdventures::TestBootstrap::Verdict::canonical_f64(0x8000000000000000), 0x8000000000000000, '-0.0 unchanged' );
    is( CodingAdventures::TestBootstrap::Verdict::canonical_f64( Math::BigInt->new('9223372036854775808') ), 0x8000000000000000, 'BigInt u64 works' );
};

subtest 'deep_equal: all unequal and equal cases (TF01 3.1, 8.2)' => sub {
    my @unequal = (
        [ 'N', 'F' ],
        [ 'N', 'I0' ],
        [ 'T', 'F' ],
        [ 'F', 'T' ],
        [ 'T', 'I1' ],
        [ 'I1', 'I2' ],
        [ 'I-1', 'I1' ],
        [ 'I10', 'I1' ],
        [ 'I1', 'D3ff0000000000000' ],
        [ 'D0000000000000000', 'D8000000000000000' ],
        [ 'D3ff0000000000000', 'D3ff0000000000001' ],
        [ 'D7ff0000000000000', 'D7ff8000000000000' ],
        [ 'D7ff0000000000000', 'Dfff0000000000000' ],
        [ 'X', 'S' ],
        [ 'X61', 'S61' ],
        [ 'X61', 'X6162' ],
        [ 'X6162', 'X6261' ],
        [ 'S61', 'S62' ],
        [ 'S', 'S00' ],
        [ 'L0', 'L1 N' ],
        [ 'L2 N T', 'L2 T N' ],
        [ 'L1 I1', 'L1 I2' ],
        [ 'L0', 'M0' ],
        [ 'M0', 'L0' ],
        [ 'M1 S61 N', 'M1 S62 N' ],
        [ 'M1 S61 N', 'M1 S61 T' ],
        [ 'M1 S61 N', 'M0' ],
        [ 'M2 N N T T', 'M2 N N T F' ],
        [ 'L1 L1 N', 'L1 L1 T' ],
    );
    for my $pair (@unequal) {
        my ( $a, $b ) = @$pair;
        for my $dir ( [ $a, $b ], [ $b, $a ] ) {
            my $v = CodingAdventures::TestBootstrap::Verdict::deep_equal( parse_val( $dir->[0] ), parse_val( $dir->[1] ) );
            ok( $v->is_fail && !$v->is_pass, "$dir->[0] != $dir->[1]" );
            is( $v->failure_id, 'not-deep-equal', 'failure_id is not-deep-equal' );
            is( $v->message, "expected $dir->[1], got $dir->[0]", 'message renders TFV tokens' );
        }
    }

    my @equal = (
        [ 'N', 'N' ],
        [ 'T', 'T' ],
        [ 'F', 'F' ],
        [ 'I5', 'I5' ],
        [ 'D7ff8000000000000', 'D7ff0000000000001' ],
        [ 'D8000000000000000', 'D8000000000000000' ],
        [ 'X00ff', 'X00ff' ],
        [ 'S6869', 'S6869' ],
        [ 'L2 I1 L1 N', 'L2 I1 L1 N' ],
        [ 'M2 N T I1 F', 'M2 I1 F N T' ],
    );
    for my $pair (@equal) {
        my $v = CodingAdventures::TestBootstrap::Verdict::deep_equal( parse_val( $pair->[0] ), parse_val( $pair->[1] ) );
        ok( $v->is_pass && !$v->is_fail, "$pair->[0] == $pair->[1]" );
    }
};

subtest 'error_is covers all three rows' => sub {
    ok( CodingAdventures::TestBootstrap::Verdict::error_is( 'A', 'A' )->is_pass, 'exact match' );
    ok( CodingAdventures::TestBootstrap::Verdict::error_is( '',  '' )->is_pass,  'empty == empty' );
    for my $case ( [ 'B', 'A' ], [ 'a', 'A' ], [ 'A ', 'A' ], [ '', 'A' ], [ 'A', '' ], [ 'A', 'AA' ] ) {
        my $v = CodingAdventures::TestBootstrap::Verdict::error_is( $case->[0], $case->[1] );
        ok( $v->is_fail, "wrong-error: $case->[0] vs $case->[1]" );
        is( $v->failure_id, 'wrong-error', 'failure_id is wrong-error' );
    }
    my $n1 = CodingAdventures::TestBootstrap::Verdict::error_is( undef, 'A' );
    is( $n1->failure_id, 'no-error', 'undef -> no-error' );
    is( $n1->message, 'expected error "A", none raised', 'no-error message' );
    my $n2 = CodingAdventures::TestBootstrap::Verdict::error_is( undef, '' );
    is( $n2->failure_id, 'no-error', 'undef vs empty -> still no-error' );
};

subtest 'closed 15-ID failure vocabulary and one-edit neighbors' => sub {
    my @vocab = qw(
      not-deep-equal no-error wrong-error panic corpus-mismatch corpus-malformed
      property-counterexample property-exhausted property-timeout property-panic
      fuzz-crash fuzz-timeout fuzz-oom fuzz-leak fuzz-panic
    );
    is( scalar(@vocab), 15, '15 registered IDs' );
    my %reg = map { $_ => 1 } @vocab;
    for my $id (@vocab) {
        ok( CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id($id), "registered: $id" );
    }

    my $neighbors = 0;
    for my $id (@vocab) {
        my @chars = split //, $id;
        my @cands = ( "$id ", " $id", "$id\n", "$id\0", uc($id), ( $id =~ s/-/_/gr ) );
        for my $i ( 0 .. $#chars ) {
            my @del = @chars;
            splice @del, $i, 1;
            push @cands, join( '', @del );
            for my $rep ( 'x', 'A', '0', '_', ' ', "\0", "\x{0430}" ) {
                my @sub = @chars;
                $sub[$i] = $rep;
                push @cands, join( '', @sub );
            }
            for my $ins ( '-', 'x', ' ', "\n" ) {
                my @in = @chars;
                splice @in, $i, 0, $ins;
                push @cands, join( '', @in );
            }
        }
        for my $cand (@cands) {
            next if $reg{$cand};
            $neighbors++;
            ok( !CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id($cand), "rejected neighbor" );
        }
    }
    cmp_ok( $neighbors, '>', 1500, "tested $neighbors neighbors" );

    # Non-string / magic / dualvar rejection
    ok( !CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id(undef), 'undef rejected' );
    ok( !CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id( [] ),  'arrayref rejected' );
    {
        package TieId;
        sub TIESCALAR { bless [], shift }
        sub FETCH { 'panic' }
    }
    tie my $tied, 'TieId';
    ok( !CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id($tied), 'tied scalar rejected' );
};

subtest 'to_value normalization' => sub {
    is( CodingAdventures::TestBootstrap::Verdict::to_value(undef)->kind, 'null', 'undef -> null' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value( CodingAdventures::TestBootstrap::Values::bool(1) )->kind, 'bool', 'Values::bool(1)' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value( CodingAdventures::TestBootstrap::Values::bool(0) )->value, 0, 'Values::bool(0)' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value(!!1)->kind, 'bool', '!!1 -> bool' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value(!!0)->value, 0, '!!0 -> bool false' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value(42)->kind, 'int', '42 -> int' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value(18446744073709551615)->kind, 'int', 'UV_MAX -> int' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value( Math::BigInt->new('12345678901234567890123') )->kind, 'int', 'BigInt -> int' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value( Math::BigInt->bnan )->kind, 'f64', 'BigInt NaN -> f64' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value(3.5)->kind, 'f64', '3.5 -> f64' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value('abc')->kind, 'bytes', 'raw string -> bytes' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value( CodingAdventures::TestBootstrap::Canon::text('abc') )->kind, 'text', 'Canon::text -> text' );
    my $u = "h\x{2603}";
    is( CodingAdventures::TestBootstrap::Verdict::to_value($u)->kind, 'text', 'flagged unicode -> text' );
    my $passthru = CodingAdventures::TestBootstrap::Tfv::Int->new(99);
    is( CodingAdventures::TestBootstrap::Verdict::to_value($passthru), $passthru, 'Tfv::Value passthrough' );
    my %uh = ( "k\x{2603}" => 1 );
    my $uhv = CodingAdventures::TestBootstrap::Verdict::to_value( \%uh );
    is( $uhv->entries->[0][0]->kind, 'text', 'utf8 hash key -> text' );
    my $fstr = '' . ( 3.5 );
    is( CodingAdventures::TestBootstrap::Verdict::to_value(3.5 + 0.0)->kind, 'f64', 'pure NV float -> f64' );
    my $s_empty_glob = *STDERR;
    ok( !eval { CodingAdventures::TestBootstrap::Verdict::to_value(\$s_empty_glob); 1 }, 'GLOB ref refused' );

    my $dv = Scalar::Util::dualvar( 5, 'five' );
    is( CodingAdventures::TestBootstrap::Verdict::to_value($dv)->kind, 'bytes', 'dualvar(5, "five") -> bytes, not int' );

    my $list = CodingAdventures::TestBootstrap::Verdict::to_value( [ 1, { a => 'x' } ] );
    is( $list->kind, 'list', 'array -> list' );
    is( $list->items->[1]->kind, 'map', 'hash -> map' );

    my @cyc;
    push @cyc, \@cyc;
    my $cv = CodingAdventures::TestBootstrap::Verdict::to_value( \@cyc );
    is( $cv->items->[0]->value, '[Circular]', 'cyclic array collapses' );

    my %hcyc;
    $hcyc{self} = \%hcyc;
    my $hv = CodingAdventures::TestBootstrap::Verdict::to_value( \%hcyc );
    is( $hv->entries->[0][1]->value, '[Circular]', 'cyclic hash collapses' );

    ok( !eval { CodingAdventures::TestBootstrap::Verdict::to_value( sub { } ); 1 }, 'code ref refused' );
    ok( !eval { CodingAdventures::TestBootstrap::Verdict::to_value( bless {}, 'Unknown' ); 1 }, 'unknown blessed ref refused' );
};

done_testing;
