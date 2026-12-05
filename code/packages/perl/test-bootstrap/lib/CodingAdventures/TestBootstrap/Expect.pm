package CodingAdventures::TestBootstrap::Expect;

# Level 1 Jest/Vitest-style assertion matchers built on TF01 deep equality
# (TF01q section 8).
#
#   use CodingAdventures::TestBootstrap::Expect qw(expect);
#   expect(1 + 1)->to_be(2);
#   expect({ a => 1, b => [2, 3] })->to_equal({ b => [2, 3], a => 1 });
#   expect(sub { die "boom\n" })->to_throw(qr/boom/);
#   expect(42)->not->to_be(43);

use strict;
use warnings;
no warnings q(portable);

use B ();
use Exporter 'import';
use Math::BigInt ();
use Scalar::Util ();

use CodingAdventures::TestBootstrap::Canon   ();
use CodingAdventures::TestBootstrap::Int     ();
use CodingAdventures::TestBootstrap::Safe    ();
use CodingAdventures::TestBootstrap::Verdict ();

our @EXPORT_OK = qw(expect);

my $IS_BOOL_FN;
BEGIN {
    if ( $^V ge v5.36.0 && defined &builtin::is_bool ) {
        $IS_BOOL_FN = eval 'sub { no warnings "experimental::builtin"; builtin::is_bool($_[0]) }';
    }
}

# ------------------------------------------------------------------ AssertionError

package CodingAdventures::TestBootstrap::Expect::AssertionError;

use overload '""' => sub { 'AssertionError: ' . $_[0]->{message} }, fallback => 1;

sub new {
    my ( $class, %args ) = @_;
    return bless {
        message  => $args{message}  || '',
        actual   => $args{actual},
        expected => $args{expected},
        operator => $args{operator},
    }, $class;
}

sub message  { return $_[0]->{message} }
sub actual   { return $_[0]->{actual} }
sub expected { return $_[0]->{expected} }
sub operator { return $_[0]->{operator} }

# ------------------------------------------------------------------ Helpers

package CodingAdventures::TestBootstrap::Expect;

sub _scalar_kind {
    my ($v) = @_;
    return 'undef' if !defined $v;
    my $c = Scalar::Util::blessed($v);
    if ( defined $c ) {
        return 'bool' if $c eq 'CodingAdventures::TestBootstrap::Values::Bool';
        return 'int'  if $c eq 'Math::BigInt' && !$v->is_nan && !$v->is_inf;
        return 'text' if $c eq 'CodingAdventures::TestBootstrap::Canon::Text';
        return "blessed:$c";
    }
    my $r = ref $v;
    return "ref:$r" if $r ne '';
    return 'bool' if $IS_BOOL_FN && $IS_BOOL_FN->($v);

    my $b = B::svref_2object( \$v );
    if ( ref($b) eq 'B::SPECIAL' ) {
        return 'bool' if ${$b} == 2 || ${$b} == 3;
        return 'undef';
    }
    my $f = $b->FLAGS;
    if ( $f & B::SVf_IOK ) {
        my $str = ( $f & B::SVf_IVisUV ) ? sprintf( '%u', $b->UVX ) : sprintf( '%d', $b->IVX );
        return 'int' if !( $f & B::SVf_POK ) || $b->PV eq $str;
    }
    if ( ( $f & B::SVf_NOK ) && !( $f & B::SVf_IOK ) ) {
        my $num = $b->NV;
        return 'float' if !( $f & B::SVf_POK ) || $b->PV eq "$num";
    }
    if ( $f & B::SVf_POK ) {
        return utf8::is_utf8($v) ? 'text' : 'bytes';
    }
    return 'undef';
}

sub _same_identity {
    my ( $a, $b ) = @_;
    my ( $ka, $kb ) = ( _scalar_kind($a), _scalar_kind($b) );
    return 0 if $ka ne $kb;
    return 1 if $ka eq 'undef';
    if ( $ka eq 'bool' ) {
        my $ba = ( Scalar::Util::blessed($a) || '' ) eq 'CodingAdventures::TestBootstrap::Values::Bool' ? ( ${$a} ? 1 : 0 ) : ( $a ? 1 : 0 );
        my $bb = ( Scalar::Util::blessed($b) || '' ) eq 'CodingAdventures::TestBootstrap::Values::Bool' ? ( ${$b} ? 1 : 0 ) : ( $b ? 1 : 0 );
        return $ba == $bb ? 1 : 0;
    }
    return CodingAdventures::TestBootstrap::Int::eq( $a, $b ) ? 1 : 0 if $ka eq 'int';
    if ( $ka eq 'float' ) {
        # Object.is semantics: NaN == NaN, -0.0 != +0.0.
        my $ba = CodingAdventures::TestBootstrap::Verdict::canonical_f64( CodingAdventures::TestBootstrap::Verdict::double_to_f64_bits($a) );
        my $bb = CodingAdventures::TestBootstrap::Verdict::canonical_f64( CodingAdventures::TestBootstrap::Verdict::double_to_f64_bits($b) );
        return $ba == $bb ? 1 : 0;
    }
    if ( $ka eq 'text' ) {
        my $ta = ( Scalar::Util::blessed($a) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($a) : $a;
        my $tb = ( Scalar::Util::blessed($b) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($b) : $b;
        return $ta eq $tb ? 1 : 0;
    }
    return $a eq $b ? 1 : 0 if $ka eq 'bytes';
    return Scalar::Util::refaddr($a) == Scalar::Util::refaddr($b) ? 1 : 0;
}

sub _same_runtime_kind {
    my ( $a, $b, $active ) = @_;
    $active ||= {};
    my ( $ka, $kb ) = ( _scalar_kind($a), _scalar_kind($b) );
    return 0 if $ka ne $kb;
    if ( $ka eq 'ref:ARRAY' ) {
        my $addr = Scalar::Util::refaddr($a);
        return 1 if $active->{$addr};
        return 0 if @{$a} != @{$b};
        $active->{$addr} = 1;
        for my $i ( 0 .. $#{$a} ) {
            if ( !_same_runtime_kind( $a->[$i], $b->[$i], $active ) ) {
                delete $active->{$addr};
                return 0;
            }
        }
        delete $active->{$addr};
        return 1;
    }
    if ( $ka eq 'ref:HASH' ) {
        my $addr = Scalar::Util::refaddr($a);
        return 1 if $active->{$addr};
        return 0 if keys %{$a} != keys %{$b};
        $active->{$addr} = 1;
        for my $k ( keys %{$a} ) {
            if ( !exists $b->{$k} || !_same_runtime_kind( $a->{$k}, $b->{$k}, $active ) ) {
                delete $active->{$addr};
                return 0;
            }
        }
        delete $active->{$addr};
        return 1;
    }
    return 1;
}

sub _is_truthy {
    my ($v) = @_;
    return 0 if !defined $v;
    my $c = Scalar::Util::blessed($v);
    if ( defined $c && $c eq 'CodingAdventures::TestBootstrap::Values::Bool' ) {
        return ${$v} ? 1 : 0;
    }
    return $v ? 1 : 0;
}

sub _compare_values {
    my ( $a, $e ) = @_;
    my ( $ka, $ke ) = ( _scalar_kind($a), _scalar_kind($e) );
    if ( ( $ka eq 'int' || $ka eq 'float' ) && ( $ke eq 'int' || $ke eq 'float' ) ) {
        return undef if ( $ka eq 'float' && $a != $a ) || ( $ke eq 'float' && $e != $e );
        if ( $ka eq 'int' && $ke eq 'int' ) {
            return CodingAdventures::TestBootstrap::Int::cmp( $a, $e );
        }
        my $fa = $ka eq 'int' && CodingAdventures::TestBootstrap::Int::is_big($a) ? $a->numify : $a;
        my $fe = $ke eq 'int' && CodingAdventures::TestBootstrap::Int::is_big($e) ? $e->numify : $e;
        return $fa <=> $fe;
    }
    if ( ( $ka eq 'bytes' || $ka eq 'text' ) && ( $ke eq 'bytes' || $ke eq 'text' ) && $ka eq $ke ) {
        my $sa = ( Scalar::Util::blessed($a) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($a) : $a;
        my $se = ( Scalar::Util::blessed($e) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($e) : $e;
        return $sa cmp $se;
    }
    return undef;
}

sub _show {
    my ($v) = @_;
    return CodingAdventures::TestBootstrap::Canon::clip(
        CodingAdventures::TestBootstrap::Canon::render($v),
        120,
    );
}

# ------------------------------------------------------------------ Expectation

package CodingAdventures::TestBootstrap::Expect::Expectation;

sub new {
    my ( $class, $actual, $is_not ) = @_;
    return bless {
        actual => $actual,
        is_not => $is_not ? 1 : 0,
    }, $class;
}

sub not {
    my ($self) = @_;
    return CodingAdventures::TestBootstrap::Expect::Expectation->new( $self->{actual}, !$self->{is_not} );
}

sub _assert {
    my ( $self, %r ) = @_;
    my $passed = $self->{is_not} ? !$r{pass} : $r{pass};
    if ( !$passed ) {
        my $msg = $self->{is_not} ? 'not ' . $r{message} : $r{message};
        die CodingAdventures::TestBootstrap::Expect::AssertionError->new(
            message  => $msg,
            actual   => exists $r{actual} ? $r{actual} : $self->{actual},
            expected => $r{expected},
            operator => $r{operator},
        );
    }
    return 1;
}

sub to_be {
    my ( $self, $expected ) = @_;
    my $a = $self->{actual};
    return $self->_assert(
        pass     => CodingAdventures::TestBootstrap::Expect::_same_identity( $a, $expected ),
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be ' . CodingAdventures::TestBootstrap::Expect::_show($expected),
        expected => $expected,
        operator => 'to_be',
    );
}

sub to_equal {
    my ( $self, $expected ) = @_;
    my $a_val = CodingAdventures::TestBootstrap::Verdict::to_value( $self->{actual} );
    my $e_val = CodingAdventures::TestBootstrap::Verdict::to_value($expected);
    return $self->_assert(
        pass     => CodingAdventures::TestBootstrap::Verdict::values_equal( $a_val, $e_val ),
        message  => 'expected '
          . CodingAdventures::TestBootstrap::Tfv::encode_value($a_val)
          . ' to equal '
          . CodingAdventures::TestBootstrap::Tfv::encode_value($e_val),
        expected => $expected,
        operator => 'to_equal',
    );
}

sub to_strict_equal {
    my ( $self, $expected ) = @_;
    my $a_val = CodingAdventures::TestBootstrap::Verdict::to_value( $self->{actual} );
    my $e_val = CodingAdventures::TestBootstrap::Verdict::to_value($expected);
    my $pass  = CodingAdventures::TestBootstrap::Verdict::values_equal( $a_val, $e_val )
      && CodingAdventures::TestBootstrap::Expect::_same_runtime_kind( $self->{actual}, $expected );
    return $self->_assert(
        pass     => $pass,
        message  => 'expected '
          . CodingAdventures::TestBootstrap::Tfv::encode_value($a_val)
          . ' to strictly equal '
          . CodingAdventures::TestBootstrap::Tfv::encode_value($e_val),
        expected => $expected,
        operator => 'to_strict_equal',
    );
}

sub to_be_truthy {
    my ($self) = @_;
    my $a = $self->{actual};
    return $self->_assert(
        pass     => CodingAdventures::TestBootstrap::Expect::_is_truthy($a),
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be truthy',
        expected => 1,
        operator => 'to_be_truthy',
    );
}

sub to_be_falsy {
    my ($self) = @_;
    my $a = $self->{actual};
    return $self->_assert(
        pass     => !CodingAdventures::TestBootstrap::Expect::_is_truthy($a),
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be falsy',
        expected => 0,
        operator => 'to_be_falsy',
    );
}

sub to_be_null {
    my ($self) = @_;
    my $a = $self->{actual};
    return $self->_assert(
        pass     => !defined $a ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be null',
        expected => undef,
        operator => 'to_be_null',
    );
}

sub to_be_undefined {
    my ($self) = @_;
    my $a = $self->{actual};
    return $self->_assert(
        pass     => !defined $a ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be undefined',
        expected => undef,
        operator => 'to_be_undefined',
    );
}

sub to_be_defined {
    my ($self) = @_;
    my $a = $self->{actual};
    return $self->_assert(
        pass     => defined $a ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be defined',
        operator => 'to_be_defined',
    );
}

sub to_be_nan {
    my ($self) = @_;
    my $a    = $self->{actual};
    my $pass = ( CodingAdventures::TestBootstrap::Expect::_scalar_kind($a) eq 'float' && $a != $a ) ? 1 : 0;
    return $self->_assert(
        pass     => $pass,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be NaN',
        operator => 'to_be_nan',
    );
}

sub to_be_instance_of {
    my ( $self, $class ) = @_;
    my $a    = $self->{actual};
    my $pass = ( defined $class && !ref $class && defined Scalar::Util::blessed($a) && UNIVERSAL::isa( $a, $class ) ) ? 1 : 0;
    return $self->_assert(
        pass     => $pass,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be instance of ' . ( defined $class ? $class : 'undef' ),
        expected => $class,
        operator => 'to_be_instance_of',
    );
}

sub to_be_greater_than {
    my ( $self, $expected ) = @_;
    my $cmp = CodingAdventures::TestBootstrap::Expect::_compare_values( $self->{actual}, $expected );
    return $self->_assert(
        pass     => ( defined $cmp && $cmp > 0 ) ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show( $self->{actual} ) . ' > ' . CodingAdventures::TestBootstrap::Expect::_show($expected),
        expected => $expected,
        operator => 'to_be_greater_than',
    );
}

sub to_be_greater_than_or_equal {
    my ( $self, $expected ) = @_;
    my $cmp = CodingAdventures::TestBootstrap::Expect::_compare_values( $self->{actual}, $expected );
    return $self->_assert(
        pass     => ( defined $cmp && $cmp >= 0 ) ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show( $self->{actual} ) . ' >= ' . CodingAdventures::TestBootstrap::Expect::_show($expected),
        expected => $expected,
        operator => 'to_be_greater_than_or_equal',
    );
}

sub to_be_less_than {
    my ( $self, $expected ) = @_;
    my $cmp = CodingAdventures::TestBootstrap::Expect::_compare_values( $self->{actual}, $expected );
    return $self->_assert(
        pass     => ( defined $cmp && $cmp < 0 ) ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show( $self->{actual} ) . ' < ' . CodingAdventures::TestBootstrap::Expect::_show($expected),
        expected => $expected,
        operator => 'to_be_less_than',
    );
}

sub to_be_less_than_or_equal {
    my ( $self, $expected ) = @_;
    my $cmp = CodingAdventures::TestBootstrap::Expect::_compare_values( $self->{actual}, $expected );
    return $self->_assert(
        pass     => ( defined $cmp && $cmp <= 0 ) ? 1 : 0,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show( $self->{actual} ) . ' <= ' . CodingAdventures::TestBootstrap::Expect::_show($expected),
        expected => $expected,
        operator => 'to_be_less_than_or_equal',
    );
}

sub to_be_close_to {
    my ( $self, $expected, $precision ) = @_;
    $precision = 2 if !defined $precision;
    my $tolerance = ( 10**(-$precision) ) / 2;
    my $a         = $self->{actual};
    my $ka        = CodingAdventures::TestBootstrap::Expect::_scalar_kind($a);
    my $ke        = CodingAdventures::TestBootstrap::Expect::_scalar_kind($expected);
    my $pass      = 0;
    if ( ( $ka eq 'int' || $ka eq 'float' ) && ( $ke eq 'int' || $ke eq 'float' ) ) {
        my $fa = $ka eq 'int' && CodingAdventures::TestBootstrap::Int::is_big($a) ? $a->numify : $a;
        my $fe = $ke eq 'int' && CodingAdventures::TestBootstrap::Int::is_big($expected) ? $expected->numify : $expected;
        if ( $fa == $fa && $fe == $fe ) {
            $pass = abs( $fa - $fe ) < $tolerance ? 1 : 0;
        }
    }
    return $self->_assert(
        pass     => $pass,
        message  => 'expected ' . CodingAdventures::TestBootstrap::Expect::_show($a) . ' to be close to ' . CodingAdventures::TestBootstrap::Expect::_show($expected) . " within tolerance $tolerance",
        expected => $expected,
        operator => 'to_be_close_to',
    );
}

sub to_contain {
    my ( $self, $item ) = @_;
    my $a    = $self->{actual};
    my $ka   = CodingAdventures::TestBootstrap::Expect::_scalar_kind($a);
    my $ki   = CodingAdventures::TestBootstrap::Expect::_scalar_kind($item);
    my $pass = 0;
    if ( ( $ka eq 'bytes' || $ka eq 'text' ) && ( $ki eq 'bytes' || $ki eq 'text' ) ) {
        my $sa = ( Scalar::Util::blessed($a) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($a) : $a;
        my $si = ( Scalar::Util::blessed($item) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($item) : $item;
        $pass = index( $sa, $si ) >= 0 ? 1 : 0;
    }
    elsif ( $ka eq 'ref:ARRAY' ) {
        my $iv = CodingAdventures::TestBootstrap::Verdict::to_value($item);
        for my $elem ( @{$a} ) {
            if ( CodingAdventures::TestBootstrap::Verdict::values_equal( CodingAdventures::TestBootstrap::Verdict::to_value($elem), $iv ) ) {
                $pass = 1;
                last;
            }
        }
    }
    elsif ( $ka eq 'ref:HASH' ) {
        my $iv = CodingAdventures::TestBootstrap::Verdict::to_value($item);
        for my $k ( keys %{$a} ) {
            my $kv = utf8::is_utf8($k)
              ? CodingAdventures::TestBootstrap::Tfv::Text->new($k)
              : CodingAdventures::TestBootstrap::Tfv::Bytes->new($k);
            if ( CodingAdventures::TestBootstrap::Verdict::values_equal( $kv, $iv ) ) {
                $pass = 1;
                last;
            }
        }
    }
    return $self->_assert(
        pass     => $pass,
        message  => 'expected collection to contain ' . CodingAdventures::TestBootstrap::Expect::_show($item),
        expected => $item,
        operator => 'to_contain',
    );
}

sub to_have_length {
    my ( $self, $expected_len ) = @_;
    my $a   = $self->{actual};
    my $ka  = CodingAdventures::TestBootstrap::Expect::_scalar_kind($a);
    my $len;
    if    ( $ka eq 'bytes' || $ka eq 'text' ) {
        my $sa = ( Scalar::Util::blessed($a) || '' ) eq 'CodingAdventures::TestBootstrap::Canon::Text'
          ? CodingAdventures::TestBootstrap::Canon::text_value($a) : $a;
        $len = length($sa);
    }
    elsif ( $ka eq 'ref:ARRAY' ) { $len = scalar @{$a} }
    elsif ( $ka eq 'ref:HASH' )  { $len = scalar keys %{$a} }
    my $pass = ( defined $len && defined $expected_len && CodingAdventures::TestBootstrap::Expect::_scalar_kind($expected_len) eq 'int' && $len == $expected_len ) ? 1 : 0;
    return $self->_assert(
        pass     => $pass,
        message  => 'expected length ' . CodingAdventures::TestBootstrap::Expect::_show($expected_len) . ', got ' . ( defined $len ? $len : 'undef' ),
        actual   => $len,
        expected => $expected_len,
        operator => 'to_have_length',
    );
}

sub to_throw {
    my ( $self, $expected ) = @_;
    my $fn = $self->{actual};
    if ( ref $fn ne 'CODE' ) {
        die CodingAdventures::TestBootstrap::Expect::AssertionError->new(
            message  => 'to_throw() requires a CODE reference',
            actual   => $fn,
            expected => $expected,
            operator => 'to_throw',
        );
    }
    my ( $status, $caught ) = CodingAdventures::TestBootstrap::Safe::call($fn);
    if ( $status eq 'ok' ) {
        return $self->_assert(
            pass     => 0,
            message  => 'expected function to throw, but it returned normally',
            expected => $expected,
            operator => 'to_throw',
        );
    }
    if ( !defined $expected ) {
        return $self->_assert(
            pass     => 1,
            message  => 'function threw',
            operator => 'to_throw',
        );
    }
    my $text = defined $caught ? "$caught" : '';
    my $pass = 0;
    if ( ref $expected eq 'Regexp' ) {
        $pass = $text =~ $expected ? 1 : 0;
    }
    elsif ( !ref $expected ) {
        my $cls = Scalar::Util::blessed($caught);
        if ( defined $cls && UNIVERSAL::isa( $caught, $expected ) ) {
            $pass = 1;
        }
        else {
            $pass = index( $text, $expected ) >= 0 ? 1 : 0;
        }
    }
    else {
        $pass = ( ref $caught && Scalar::Util::refaddr($caught) == Scalar::Util::refaddr($expected) ) ? 1 : 0;
    }
    return $self->_assert(
        pass     => $pass,
        message  => 'expected error matching ' . CodingAdventures::TestBootstrap::Expect::_show($expected) . ', got ' . CodingAdventures::TestBootstrap::Expect::_show($text),
        actual   => $caught,
        expected => $expected,
        operator => 'to_throw',
    );
}

package CodingAdventures::TestBootstrap::Expect;

sub expect {
    my ($actual) = @_;
    return CodingAdventures::TestBootstrap::Expect::Expectation->new( $actual, 0 );
}

1;
