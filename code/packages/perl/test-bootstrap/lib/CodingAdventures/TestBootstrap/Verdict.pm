package CodingAdventures::TestBootstrap::Verdict;

# Pure verdict core, closed 15-ID failure vocabulary, IEEE-754 float64 bit
# operations, structural deep equality, and Perl->TfvValue normalization
# (TF01 sections 3, 5.3, and 8.2).
#
# Nothing in this module prints to stdout or reads external configuration.

use strict;
use warnings;
no warnings q(portable);

use B ();
use Math::BigInt ();
use Scalar::Util ();

use CodingAdventures::TestBootstrap::Canon  ();
use CodingAdventures::TestBootstrap::Int    ();
use CodingAdventures::TestBootstrap::Safe   ();
use CodingAdventures::TestBootstrap::Tfv    ();
use CodingAdventures::TestBootstrap::Values ();

use constant {
    FID_NOT_DEEP_EQUAL        => 'not-deep-equal',
    FID_NO_ERROR              => 'no-error',
    FID_WRONG_ERROR           => 'wrong-error',
    FID_PANIC                 => 'panic',
    FID_CORPUS_MISMATCH       => 'corpus-mismatch',
    FID_CORPUS_MALFORMED      => 'corpus-malformed',
    FID_PROPERTY_COUNTEREXAMPLE => 'property-counterexample',
    FID_PROPERTY_EXHAUSTED    => 'property-exhausted',
    FID_PROPERTY_TIMEOUT      => 'property-timeout',
    FID_PROPERTY_PANIC        => 'property-panic',
    FID_FUZZ_CRASH            => 'fuzz-crash',
    FID_FUZZ_TIMEOUT          => 'fuzz-timeout',
    FID_FUZZ_OOM              => 'fuzz-oom',
    FID_FUZZ_LEAK             => 'fuzz-leak',
    FID_FUZZ_PANIC            => 'fuzz-panic',
};

our @ALL_REGISTERED_FAILURE_IDS = (
    FID_NOT_DEEP_EQUAL,
    FID_NO_ERROR,
    FID_WRONG_ERROR,
    FID_PANIC,
    FID_CORPUS_MISMATCH,
    FID_CORPUS_MALFORMED,
    FID_PROPERTY_COUNTEREXAMPLE,
    FID_PROPERTY_EXHAUSTED,
    FID_PROPERTY_TIMEOUT,
    FID_PROPERTY_PANIC,
    FID_FUZZ_CRASH,
    FID_FUZZ_TIMEOUT,
    FID_FUZZ_OOM,
    FID_FUZZ_LEAK,
    FID_FUZZ_PANIC,
);

my %REGISTERED = map { $_ => 1 } @ALL_REGISTERED_FAILURE_IDS;
my $IS_BOOL_FN;
BEGIN {
    if ( $^V ge v5.36.0 && defined &builtin::is_bool ) {
        $IS_BOOL_FN = eval 'sub { no warnings "experimental::builtin"; builtin::is_bool($_[0]) }';
    }
}

# Returns 1 iff `$candidate` is a plain, untied, non-reference string matching
# one of the 15 registered TF01 section 5.3 failure IDs.
sub is_registered_failure_id {
    return 0 if defined tied $_[0] || !defined $_[0] || ref $_[0];
    my $b = B::svref_2object( \$_[0] );
    return 0 if ref($b) eq 'B::SPECIAL';
    return 0 if $b->FLAGS & CodingAdventures::TestBootstrap::Safe::MAGIC;
    my $candidate = $_[0];
    return 0 if $candidate !~ /\A[a-z-]+\z/;
    return exists $REGISTERED{$candidate} ? 1 : 0;
}

# ------------------------------------------------------------------ Verdict

my $PASS_SINGLETON = bless { ok => 1, failure_id => undef, message => '' }, __PACKAGE__;

sub pass { return $PASS_SINGLETON }

# Constructs a Fail verdict. Deliberately does NOT validate `$failure_id` here
# so callers/tests can construct unregistered IDs and verify that Harness::Suite
# enforces the closed vocabulary at the TAP serialization boundary.
sub fail {
    my ( $failure_id, $message ) = @_;
    return bless {
        ok         => 0,
        failure_id => $failure_id,
        message    => defined $message ? "$message" : '',
    }, __PACKAGE__;
}

sub is_pass    { return $_[0]->{ok} ? 1 : 0 }
sub is_fail    { return $_[0]->{ok} ? 0 : 1 }
sub failure_id { return $_[0]->{failure_id} }
sub message    { return $_[0]->{message} }

# --------------------------------------------------- IEEE-754 float64 bit ops

sub double_to_f64_bits {
    my ($value) = @_;
    return unpack( 'Q>', pack( 'd>', $value ) );
}

sub f64_bits_to_double {
    my ($bits) = @_;
    my $uv = CodingAdventures::TestBootstrap::Int::is_big($bits)
      ? CodingAdventures::TestBootstrap::Int::to_u64($bits)
      : ( $bits & CodingAdventures::TestBootstrap::Tfv::U64_MASK );
    return unpack( 'd>', pack( 'Q>', $uv ) );
}

sub canonical_f64 {
    my ($bits) = @_;
    my $uv = CodingAdventures::TestBootstrap::Int::is_big($bits)
      ? CodingAdventures::TestBootstrap::Int::to_u64($bits)
      : ( $bits & CodingAdventures::TestBootstrap::Tfv::U64_MASK );
    return CodingAdventures::TestBootstrap::Tfv::_canonical_f64_bits($uv);
}

# ------------------------------------------------------------ Pure core checks

sub values_equal {
    my ( $a, $b ) = @_;
    die "values_equal expects Tfv::Value arguments\n"
      if !Scalar::Util::blessed($a)
      || !Scalar::Util::blessed($b)
      || !$a->isa('CodingAdventures::TestBootstrap::Tfv::Value')
      || !$b->isa('CodingAdventures::TestBootstrap::Tfv::Value');
    return CodingAdventures::TestBootstrap::Tfv::ast_equal( $a, $b );
}

sub deep_equal {
    my ( $actual, $expected ) = @_;
    return pass() if values_equal( $actual, $expected );
    return fail(
        FID_NOT_DEEP_EQUAL,
        'expected '
          . CodingAdventures::TestBootstrap::Tfv::encode_value($expected)
          . ', got '
          . CodingAdventures::TestBootstrap::Tfv::encode_value($actual),
    );
}

sub _quote_id {
    my ($s) = @_;
    my $copy = $s;
    utf8::encode($copy) if utf8::is_utf8($copy);
    return '"' . CodingAdventures::TestBootstrap::Canon::escape( $copy, 1 ) . '"';
}

sub error_is {
    my ( $raised, $expected_id ) = @_;
    die "expected_id must be a string\n" if !defined $expected_id || ref $expected_id;
    if ( !defined $raised ) {
        return fail( FID_NO_ERROR, 'expected error ' . _quote_id($expected_id) . ', none raised' );
    }
    die "raised error id must be undef or a string\n" if ref $raised;
    return pass() if $raised eq $expected_id;
    return fail(
        FID_WRONG_ERROR,
        'expected error ' . _quote_id($expected_id) . ', got ' . _quote_id($raised),
    );
}

# ---------------------------------------------- Native Perl -> Tfv::Value

sub _to_value_inner {
    my ( $val, $active ) = @_;
    return CodingAdventures::TestBootstrap::Tfv::Null->new() if !defined $val;

    my $cls = Scalar::Util::blessed($val);
    if ( defined $cls ) {
        return $val if $val->isa('CodingAdventures::TestBootstrap::Tfv::Value');
        if ( $cls eq 'CodingAdventures::TestBootstrap::Values::Bool' ) {
            return CodingAdventures::TestBootstrap::Tfv::Bool->new( ${$val} ? 1 : 0 );
        }
        if ( $cls eq 'CodingAdventures::TestBootstrap::Canon::Text' ) {
            return CodingAdventures::TestBootstrap::Tfv::Text->new( CodingAdventures::TestBootstrap::Canon::text_value($val) );
        }
        if ( $cls eq 'Math::BigInt' ) {
            if ( $val->is_nan || $val->is_inf ) {
                return CodingAdventures::TestBootstrap::Tfv::F64->new( double_to_f64_bits( $val->numify ) );
            }
            return CodingAdventures::TestBootstrap::Tfv::Int->new($val);
        }
        die "cannot convert blessed object of class '$cls' to Tfv::Value\n";
    }

    my $r = ref $val;
    if ( $r eq 'ARRAY' ) {
        my $addr = Scalar::Util::refaddr($val);
        return CodingAdventures::TestBootstrap::Tfv::Text->new('[Circular]') if $active->{$addr};
        $active->{$addr} = 1;
        my @items = map { _to_value_inner( $_, $active ) } @{$val};
        delete $active->{$addr};
        return CodingAdventures::TestBootstrap::Tfv::List->new( \@items );
    }
    if ( $r eq 'HASH' ) {
        my $addr = Scalar::Util::refaddr($val);
        return CodingAdventures::TestBootstrap::Tfv::Text->new('[Circular]') if $active->{$addr};
        $active->{$addr} = 1;
        my @entries;
        for my $k ( sort { $a cmp $b } keys %{$val} ) {
            my $kv = utf8::is_utf8($k)
              ? CodingAdventures::TestBootstrap::Tfv::Text->new($k)
              : CodingAdventures::TestBootstrap::Tfv::Bytes->new($k);
            push @entries, [ $kv, _to_value_inner( $val->{$k}, $active ) ];
        }
        delete $active->{$addr};
        return CodingAdventures::TestBootstrap::Tfv::Map->new( \@entries );
    }
    die "cannot convert reference of type '$r' to Tfv::Value\n" if $r ne '';

    if ( $IS_BOOL_FN && $IS_BOOL_FN->($val) ) {
        return CodingAdventures::TestBootstrap::Tfv::Bool->new( $val ? 1 : 0 );
    }

    my $b = B::svref_2object( \$val );
    if ( ref($b) eq 'B::SPECIAL' ) {
        return CodingAdventures::TestBootstrap::Tfv::Bool->new( ${$b} == 2 ? 1 : 0 )
          if ${$b} == 2 || ${$b} == 3;
        return CodingAdventures::TestBootstrap::Tfv::Null->new();
    }

    my $f = $b->FLAGS;
    if ( $f & B::SVf_IOK ) {
        my $str = ( $f & B::SVf_IVisUV ) ? sprintf( '%u', $b->UVX ) : sprintf( '%d', $b->IVX );
        if ( !( $f & B::SVf_POK ) || $b->PV eq $str ) {
            my $num = ( $f & B::SVf_IVisUV ) ? CodingAdventures::TestBootstrap::Int::from_u64( $b->UVX ) : $b->IVX;
            return CodingAdventures::TestBootstrap::Tfv::Int->new($num);
        }
    }
    if ( ( $f & B::SVf_NOK ) && !( $f & B::SVf_IOK ) ) {
        my $num = $b->NV;
        if ( !( $f & B::SVf_POK ) || $b->PV eq "$num" ) {
            return CodingAdventures::TestBootstrap::Tfv::F64->new( double_to_f64_bits($num) );
        }
    }
    if ( $f & B::SVf_POK ) {
        return utf8::is_utf8($val)
          ? CodingAdventures::TestBootstrap::Tfv::Text->new($val)
          : CodingAdventures::TestBootstrap::Tfv::Bytes->new($val);
    }
    return CodingAdventures::TestBootstrap::Tfv::Null->new();
}

sub to_value {
    my ($val) = @_;
    return _to_value_inner( $val, {} );
}

1;
