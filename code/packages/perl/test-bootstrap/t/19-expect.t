use strict;
use warnings;
use Test::More;
use Math::BigInt;

use CodingAdventures::TestBootstrap;
use CodingAdventures::TestBootstrap::Expect qw(expect);

my $Values = 'CodingAdventures::TestBootstrap::Values';
my $Canon  = 'CodingAdventures::TestBootstrap::Canon';

sub fails_expect {
    my ( $name, $code, $pattern ) = @_;
    my $ok  = eval { $code->(); 1 };
    my $err = $@;
    ok( !$ok, "$name: failed as expected" );
    isa_ok( $err, 'CodingAdventures::TestBootstrap::Expect::AssertionError', "$name: AssertionError" );
    if ( defined $pattern ) {
        like( "$err", $pattern, "$name: message matches" );
    }
    return $err;
}

subtest 'to_be and .not' => sub {
    ok( expect(5)->to_be(5), 'int to_be int' );
    ok( expect(5)->not->to_be(5.0), 'int is not float' );
    ok( expect(5)->not->to_be('5'), 'int is not string' );
    ok( expect(0.0)->not->to_be(-0.0), '+0.0 is not -0.0' );
    my $nan = ( 9**9**9 ) / ( 9**9**9 );
    ok( expect($nan)->to_be($nan), 'NaN to_be NaN' );
    ok( expect(undef)->to_be(undef), 'undef to_be undef' );
    ok( expect(!!1)->to_be(!!1), 'bool true to_be bool true' );
    ok( expect(!!1)->not->to_be(1), 'bool true is not 1' );
    ok( expect('hi')->to_be('hi'), 'bytes to_be bytes' );
    my $arr = [ 1, 2 ];
    ok( expect($arr)->to_be($arr), 'same arrayref' );
    ok( expect( [ 1, 2 ] )->not->to_be( [ 1, 2 ] ), 'distinct arrayrefs' );
    my $e = fails_expect( 'to_be mismatch', sub { expect(1)->to_be(2) }, qr/AssertionError: expected 1 to be 2/ );
    is( $e->operator, 'to_be', 'operator accessor' );
    is( $e->actual,   1,       'actual accessor' );
    is( $e->expected, 2,       'expected accessor' );
    fails_expect( 'not->to_be mismatch', sub { expect(1)->not->to_be(1) }, qr/AssertionError: not / );
};

subtest 'to_equal and to_strict_equal' => sub {
    ok( expect( { a => 1, b => [ 2, 3 ] } )->to_equal( { b => [ 2, 3 ], a => 1 } ), 'hash order ignored' );
    ok( expect( [ 1, 2 ] )->not->to_equal( [ 2, 1 ] ), 'list order preserved' );
    ok( expect('a')->not->to_equal( CodingAdventures::TestBootstrap::Canon::text('a') ), 'bytes != text' );
    ok( expect(0.0)->not->to_equal(-0.0), '-0.0 != +0.0' );
    ok( expect( CodingAdventures::TestBootstrap::Canon::text('abc') )->to_be( CodingAdventures::TestBootstrap::Canon::text('abc') ), 'Canon::Text to_be' );
    ok( expect( [ 1, { x => 'hi' } ] )->to_strict_equal( [ 1, { x => 'hi' } ] ), 'to_strict_equal passes' );
    ok( expect( [ 1, 2 ] )->not->to_strict_equal( [ 1, 2.0 ] ), 'to_strict_equal catches array element kind diff' );
    ok( expect( [1] )->not->to_strict_equal( [ 1, 2 ] ), 'to_strict_equal catches array len diff' );
    ok( expect( { a => 1 } )->not->to_strict_equal( { a => 1.0 } ), 'to_strict_equal catches hash value kind diff' );
    ok( expect( { a => 1 } )->not->to_strict_equal( { a => 1, b => 2 } ), 'to_strict_equal catches hash size diff' );
    my @c1; push @c1, \@c1;
    ok( expect( \@c1 )->to_strict_equal( \@c1 ), 'to_strict_equal handles cyclic array' );
    my %hc1; $hc1{s} = \%hc1;
    ok( expect( \%hc1 )->to_strict_equal( \%hc1 ), 'to_strict_equal handles cyclic hash' );
    ok( expect( CodingAdventures::TestBootstrap::Values::bool(1) )->not->to_strict_equal(1), 'bool != int' );
    fails_expect( 'to_equal fail', sub { expect( [1] )->to_equal( [2] ) }, qr/to equal/ );
    fails_expect( 'to_strict_equal fail', sub { expect(1)->to_strict_equal(1.0) }, qr/to strictly equal/ );
};

subtest 'truthy, falsy, null, defined, undefined, NaN, instance_of' => sub {
    ok( expect(1)->to_be_truthy, '1 is truthy' );
    ok( expect( CodingAdventures::TestBootstrap::Values::bool(1) )->to_be_truthy, 'Values::bool(1) is truthy' );
    ok( expect(0)->to_be_falsy, '0 is falsy' );
    ok( expect( CodingAdventures::TestBootstrap::Values::bool(0) )->to_be_falsy, 'Values::bool(0) is falsy' );
    ok( expect(undef)->to_be_null, 'undef is null' );
    ok( expect(undef)->to_be_undefined, 'undef is undefined' );
    ok( expect(0)->to_be_defined, '0 is defined' );
    ok( expect(undef)->not->to_be_defined, 'undef is not defined' );

    my $nan = ( 9**9**9 ) / ( 9**9**9 );
    ok( expect($nan)->to_be_nan, 'NaN is NaN' );
    ok( expect(1.0)->not->to_be_nan, '1.0 is not NaN' );
    ok( expect('abc')->not->to_be_nan, 'string is not NaN without warning' );

    my $big = Math::BigInt->new(10);
    ok( expect($big)->to_be_instance_of('Math::BigInt'), 'instance of Math::BigInt' );
    ok( expect(10)->not->to_be_instance_of('Math::BigInt'), 'plain scalar not instance' );
};

subtest 'ordering and to_be_close_to' => sub {
    ok( expect(5)->to_be_greater_than(4), '5 > 4' );
    ok( expect(5)->to_be_greater_than_or_equal(5), '5 >= 5' );
    ok( expect(4)->to_be_less_than(5), '4 < 5' );
    ok( expect(5)->to_be_less_than_or_equal(5), '5 <= 5' );
    ok( expect( Math::BigInt->new('100000000000000000000') )->to_be_greater_than(99), 'BigInt > int' );
    ok( expect( Math::BigInt->new('100000000000000000000') )->to_be_greater_than(99.5), 'BigInt > float' );
    ok( expect(100.5)->to_be_greater_than( Math::BigInt->new('100') ), 'float > BigInt' );
    ok( expect( CodingAdventures::TestBootstrap::Canon::text('b') )->to_be_greater_than( CodingAdventures::TestBootstrap::Canon::text('a') ), 'Canon::Text >' );
    ok( expect('b')->to_be_greater_than('a'), 'string >' );
    ok( expect('5')->not->to_be_greater_than(4), 'string is not numerically compared to int' );
    ok( expect(0.1 + 0.2)->to_be_close_to( 0.3, 2 ), '0.1 + 0.2 close to 0.3' );
    ok( expect( Math::BigInt->new(10) )->to_be_close_to( 10.0, 2 ), 'BigInt close to float' );
    ok( expect(0.1)->not->to_be_close_to( 0.2, 2 ), '0.1 not close to 0.2' );
};

subtest 'to_contain, to_have_length, and to_throw' => sub {
    ok( expect('hello world')->to_contain('world'), 'string contains' );
    ok( expect( CodingAdventures::TestBootstrap::Canon::text('hello') )->to_contain( CodingAdventures::TestBootstrap::Canon::text('ell') ), 'Canon::Text contains' );
    ok( expect( [ 1, { a => 2 }, 3 ] )->to_contain( { a => 2 } ), 'array contains deep-equal map' );
    ok( expect( { alpha => 1, "k\x{2603}" => 2 } )->to_contain('alpha'), 'hash contains key' );
    ok( expect( { "k\x{2603}" => 2 } )->to_contain("k\x{2603}"), 'hash contains unicode key' );
    ok( expect( { alpha => 1 } )->not->to_contain('gamma'), 'hash does not contain missing key' );

    ok( expect('abc')->to_have_length(3), 'string length' );
    ok( expect( CodingAdventures::TestBootstrap::Canon::text('abcd') )->to_have_length(4), 'Canon::Text length' );
    ok( expect( [ 1, 2 ] )->to_have_length(2), 'array length' );
    ok( expect( { a => 1 } )->to_have_length(1), 'hash length' );
    fails_expect( 'wrong length', sub { expect('ab')->to_have_length(3) }, qr/expected length 3, got 2/ );

    ok( expect( sub { die "kaboom\n" } )->to_throw(), 'throws anything' );
    ok( expect( sub { die "kaboom\n" } )->to_throw('kaboom'), 'throws substring' );
    ok( expect( sub { die "kaboom\n" } )->to_throw(qr/^kaboom/), 'throws regexp' );
    ok( expect( sub { die CodingAdventures::TestBootstrap::Tfv::Error->new( 1, 'bad' ) } )->to_throw('CodingAdventures::TestBootstrap::Tfv::Error'), 'throws class' );
    my $sentinel = bless {}, 'Sentinel';
    ok( expect( sub { die $sentinel } )->to_throw($sentinel), 'throws exact ref' );
    ok( expect( sub { 42 } )->not->to_throw(), 'not->to_throw when returns normally' );
    fails_expect( 'did not throw', sub { expect( sub { 42 } )->to_throw() }, qr/returned normally/ );
    fails_expect( 'non-code to_throw', sub { expect(42)->to_throw() }, qr/requires a CODE reference/ );
};

done_testing;
