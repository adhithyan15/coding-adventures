package CodingAdventures::TestBootstrap::Tfv;

# Strict parser, validator, typed AST, and canonical encoder for TFV v1
# (TF01 sections 2 and 8.1).
#
#   tfv 1
#   # comment
#   <id> R<n> K<field> <value> K<field> <value> ...
#
# A value is one of:
#
#   N                    null
#   T  F                 true, false
#   I<int>               canonical decimal integer, at most 1000 digits
#   D<16 hex>            IEEE-754 bit pattern, lowercase
#   X<hex>               raw bytes as even-length lowercase hex (`X` = empty)
#   S<hex>               UTF-8 text as even-length lowercase hex (`S` = empty)
#   L<n> v1 ... vn       ordered list of n values
#   M<n> k1 v1 ... kn vn ordered map of n entries; no two keys deep-equal
#
# Tokens are separated by exactly one ASCII space. Rejected: uppercase or
# odd-length hex, `I-0`, `I007`, a count that disagrees with the tokens, trailing
# tokens, doubled spaces, a duplicate field or record id, invalid UTF-8 inside S,
# a carriage return in a record line, nesting deeper than 64 containers, and
# integers of more than 1000 digits.
#
# Every accepted record line is canonical: `encode_record` reproduces the exact
# input record line byte-for-byte.

use strict;
use warnings;
no warnings q(portable);

use Scalar::Util ();

use CodingAdventures::TestBootstrap::Canon ();
use CodingAdventures::TestBootstrap::Int   ();

use constant {
    HEADER         => 'tfv 1',
    MAX_DEPTH      => 64,
    MAX_INT_DIGITS => 1000,
    MAX_INPUT      => 1 << 20,
    F64_NAN_BITS   => 0x7FF8000000000000,
    F64_EXP_MASK   => 0x7FF,
    F64_MANT_MASK  => 0x000FFFFFFFFFFFFF,
    U64_MASK       => 0xFFFFFFFFFFFFFFFF,
};

# ------------------------------------------------------------------ AST types

package CodingAdventures::TestBootstrap::Tfv::Failure;

package CodingAdventures::TestBootstrap::Tfv::Error;

use overload '""' => sub { 'TfvError(line ' . $_[0]->{line} . ': ' . $_[0]->{message} . ')' }, fallback => 1;

sub new {
    my ( $class, $line, $message ) = @_;
    return bless { line => $line, message => $message }, $class;
}

sub line    { return $_[0]->{line} }
sub message { return $_[0]->{message} }

package CodingAdventures::TestBootstrap::Tfv::Value;

sub kind { die "abstract Tfv::Value\n" }

package CodingAdventures::TestBootstrap::Tfv::Null;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
my $NULL_SINGLETON = bless {}, __PACKAGE__;
sub new  { return $NULL_SINGLETON }
sub kind { return 'null' }

package CodingAdventures::TestBootstrap::Tfv::Bool;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
my $TRUE_SINGLETON  = bless { value => 1 }, __PACKAGE__;
my $FALSE_SINGLETON = bless { value => 0 }, __PACKAGE__;
sub new   { return $_[1] ? $TRUE_SINGLETON : $FALSE_SINGLETON }
sub kind  { return 'bool' }
sub value { return $_[0]->{value} }

package CodingAdventures::TestBootstrap::Tfv::Int;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
sub new {
    my ( $class, $v ) = @_;
    $v = CodingAdventures::TestBootstrap::Int::check( $v, 'Tfv::Int' );
    return bless { value => $v }, $class;
}
sub kind  { return 'int' }
sub value { return $_[0]->{value} }

package CodingAdventures::TestBootstrap::Tfv::F64;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
sub new {
    my ( $class, $bits ) = @_;
    my $uv = CodingAdventures::TestBootstrap::Int::is_big($bits)
      ? CodingAdventures::TestBootstrap::Int::to_u64($bits)
      : ( CodingAdventures::TestBootstrap::Int::check( $bits, 'Tfv::F64' ) & CodingAdventures::TestBootstrap::Tfv::U64_MASK );
    $uv = CodingAdventures::TestBootstrap::Int::to_u64($uv) if CodingAdventures::TestBootstrap::Int::is_big($uv);
    return bless { bits => $uv }, $class;
}
sub kind { return 'f64' }
sub bits { return $_[0]->{bits} }

package CodingAdventures::TestBootstrap::Tfv::Bytes;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
sub new {
    my ( $class, $bytes ) = @_;
    die "Tfv::Bytes requires a defined non-reference string\n" if !defined $bytes || ref $bytes;
    my $copy = $bytes;
    if ( utf8::is_utf8($copy) ) {
        utf8::downgrade( $copy, 1 ) or utf8::encode($copy);
    }
    return bless { value => $copy }, $class;
}
sub kind  { return 'bytes' }
sub value { return $_[0]->{value} }

package CodingAdventures::TestBootstrap::Tfv::Text;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
sub new {
    my ( $class, $text ) = @_;
    die "Tfv::Text requires a defined non-reference string\n" if !defined $text || ref $text;
    my $octets = $text;
    if ( utf8::is_utf8($octets) ) {
        die "Tfv::Text contains surrogate or out-of-range code point\n"
          if $octets =~ /[\x{D800}-\x{DFFF}]|[^\x{0}-\x{10FFFF}]/;
        utf8::encode($octets);
    }
    else {
        die "Tfv::Text bytes are not strict UTF-8\n" if !CodingAdventures::TestBootstrap::Canon::utf8_valid($octets);
    }
    return bless { value => $octets }, $class;
}
sub kind  { return 'text' }
sub value { return $_[0]->{value} }

package CodingAdventures::TestBootstrap::Tfv::List;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
sub new {
    my ( $class, $items ) = @_;
    die "Tfv::List requires an array reference\n" if ref $items ne 'ARRAY';
    return bless { items => [ @{$items} ] }, $class;
}
sub kind  { return 'list' }
sub items { return $_[0]->{items} }

package CodingAdventures::TestBootstrap::Tfv::Map;
our @ISA = ('CodingAdventures::TestBootstrap::Tfv::Value');
sub new {
    my ( $class, $entries ) = @_;
    die "Tfv::Map requires an array reference of [key, value] pairs\n" if ref $entries ne 'ARRAY';
    return bless { entries => [ map { [ $_->[0], $_->[1] ] } @{$entries} ] }, $class;
}
sub kind    { return 'map' }
sub entries { return $_[0]->{entries} }

package CodingAdventures::TestBootstrap::Tfv::Record;
sub new {
    my ( $class, $id, $fields, $order ) = @_;
    die "Tfv::Record requires fields hashref\n" if ref $fields ne 'HASH';
    my @ord = defined $order ? @{$order} : sort keys %{$fields};
    return bless { id => $id, fields => { %{$fields} }, fields_order => \@ord }, $class;
}
sub id           { return $_[0]->{id} }
sub fields       { return $_[0]->{fields} }
sub fields_order { return $_[0]->{fields_order} }
sub field        { return $_[0]->{fields}{ $_[1] } }

# ------------------------------------------------------------------ Parser

package CodingAdventures::TestBootstrap::Tfv;

sub _q {
    my ($text) = @_;
    my $shown = length($text) > 64 ? substr( $text, 0, 64 ) . '...' : $text;
    return '"' . CodingAdventures::TestBootstrap::Canon::escape( $shown, 1 ) . '"';
}

sub _fail { die bless { message => $_[0] }, 'CodingAdventures::TestBootstrap::Tfv::Failure' }

sub _lower_hex_bytes {
    my ($text) = @_;
    return undef if length($text) % 2 != 0 || $text !~ /\A[0-9a-f]*\z/;
    return pack 'H*', $text;
}

sub _canonical_nat {
    my ($text) = @_;
    _fail('empty count') if $text eq '';
    _fail( 'non-digit in count ' . _q($text) ) if $text !~ /\A[0-9]+\z/;
    _fail( 'leading zero in count ' . _q($text) ) if length($text) > 1 && substr( $text, 0, 1 ) eq '0';
    _fail( 'count ' . _q($text) . ' too large' ) if length($text) > 9;
    return 0 + $text;
}

sub _valid_int {
    my ($body) = @_;
    my $neg    = substr( $body, 0, 1 ) eq '-';
    my $digits = $neg ? substr( $body, 1 ) : $body;
    _fail('empty integer') if $digits eq '';
    _fail( 'non-digit in integer ' . _q($body) ) if $digits !~ /\A[0-9]+\z/;
    _fail( 'non-canonical integer ' . _q($body) ) if substr( $digits, 0, 1 ) eq '0' && ( length($digits) > 1 || $neg );
    _fail( 'integer of ' . length($digits) . ' digits exceeds ' . MAX_INT_DIGITS ) if length($digits) > MAX_INT_DIGITS;
}

sub _next_token {
    my ($r) = @_;
    _fail('record ends early') if $r->{pos} >= @{ $r->{tokens} };
    return $r->{tokens}[ $r->{pos}++ ];
}

sub _canonical_f64_bits {
    my ($bits) = @_;
    my $masked = $bits & U64_MASK;
    my $exp    = ( $masked >> 52 ) & F64_EXP_MASK;
    my $mant   = $masked & F64_MANT_MASK;
    return F64_NAN_BITS if $exp == F64_EXP_MASK && $mant != 0;
    return $masked;
}

# Pure AST equality used for duplicate map key detection during parsing and
# re-used by Verdict::values_equal.
sub ast_equal {
    my ( $a, $b ) = @_;
    my $ka = $a->kind;
    return 0 if $ka ne $b->kind;
    return 1 if $ka eq 'null';
    return ( $a->{value} ? 1 : 0 ) == ( $b->{value} ? 1 : 0 ) ? 1 : 0 if $ka eq 'bool';
    return CodingAdventures::TestBootstrap::Int::eq( $a->{value}, $b->{value} ) ? 1 : 0 if $ka eq 'int';
    return _canonical_f64_bits( $a->{bits} ) == _canonical_f64_bits( $b->{bits} ) ? 1 : 0 if $ka eq 'f64';
    return ( $a->{value} eq $b->{value} ) ? 1 : 0 if $ka eq 'bytes' || $ka eq 'text';
    if ( $ka eq 'list' ) {
        my ( $ia, $ib ) = ( $a->{items}, $b->{items} );
        return 0 if @{$ia} != @{$ib};
        for my $i ( 0 .. $#{$ia} ) {
            return 0 if !ast_equal( $ia->[$i], $ib->[$i] );
        }
        return 1;
    }
    if ( $ka eq 'map' ) {
        my ( $ea, $eb ) = ( $a->{entries}, $b->{entries} );
        return 0 if @{$ea} != @{$eb};
        my @matched = (0) x scalar( @{$eb} );
        for my $pa ( @{$ea} ) {
            my $found = 0;
            for my $j ( 0 .. $#{$eb} ) {
                next if $matched[$j];
                if ( ast_equal( $pa->[0], $eb->[$j][0] ) && ast_equal( $pa->[1], $eb->[$j][1] ) ) {
                    $matched[$j] = 1;
                    $found = 1;
                    last;
                }
            }
            return 0 if !$found;
        }
        return 1;
    }
    return 0;
}

# Walks the tokens of one record. When `$build` is false (for `validate`), returns
# a canonical deep-equality key string; when `$build` is true (for `parse_file`),
# returns a `Tfv::Value` AST object.
sub _container {
    my ( $r, $tag, $body, $depth, $build ) = @_;
    _fail( 'nesting deeper than ' . MAX_DEPTH ) if $depth + 1 > MAX_DEPTH;
    my $count = _canonical_nat($body);
    if ( $tag eq 'L' ) {
        my @items;
        push @items, _value( $r, $depth + 1, $build ) for 1 .. $count;    # never reserve memory from a count
        return CodingAdventures::TestBootstrap::Tfv::List->new( \@items ) if $build;
        return 'L[' . join( ',', @items ) . ',]';
    }
    if ($build) {
        my @entries;
        for ( 1 .. $count ) {
            my $k = _value( $r, $depth + 1, 1 );
            my $v = _value( $r, $depth + 1, 1 );
            for my $seen (@entries) {
                _fail('duplicate map key') if ast_equal( $seen->[0], $k );
            }
            push @entries, [ $k, $v ];
        }
        return CodingAdventures::TestBootstrap::Tfv::Map->new( \@entries );
    }
    my ( %keys, @entries );
    for ( 1 .. $count ) {
        my $k = _value( $r, $depth + 1, 0 );
        my $v = _value( $r, $depth + 1, 0 );
        _fail('duplicate map key') if $keys{$k}++;
        push @entries, "($k=>$v)";
    }
    return 'M{' . join( '', sort { $a cmp $b } @entries ) . '}';
}

sub _value {
    my ( $r, $depth, $build ) = @_;
    my $tok  = _next_token($r);
    my $tag  = substr( $tok, 0, 1 );
    my $body = substr( $tok, 1 );
    if ( $tag eq 'N' || $tag eq 'T' || $tag eq 'F' ) {
        _fail( 'unexpected body in ' . _q($tok) ) if $body ne '';
        if ($build) {
            return CodingAdventures::TestBootstrap::Tfv::Null->new() if $tag eq 'N';
            return CodingAdventures::TestBootstrap::Tfv::Bool->new( $tag eq 'T' ? 1 : 0 );
        }
        return $tag;
    }
    if ( $tag eq 'I' ) {
        _valid_int($body);
        return CodingAdventures::TestBootstrap::Tfv::Int->new( CodingAdventures::TestBootstrap::Int::parse($body) ) if $build;
        return $tok;
    }
    if ( $tag eq 'D' ) {
        my $raw = length($body) == 16 ? _lower_hex_bytes($body) : undef;
        _fail( 'float needs exactly 16 lowercase hex digits: ' . _q($tok) ) if !defined $raw;
        return CodingAdventures::TestBootstrap::Tfv::F64->new( unpack( 'Q>', $raw ) ) if $build;
        my ( $b1, $b2 ) = unpack 'C2', $raw;
        my $exp = ( ( $b1 & 0x7F ) << 4 ) | ( $b2 >> 4 );
        my $mantissa_zero = ( $b2 & 0x0F ) == 0 && substr( $raw, 2, 6 ) eq "\0" x 6;
        # Every NaN equals every NaN; -0 and +0 stay distinct.
        return 'Dnan' if $exp == 0x7FF && !$mantissa_zero;
        return $tok;
    }
    if ( $tag eq 'X' ) {
        my $raw = _lower_hex_bytes($body);
        _fail( 'bytes need even-length lowercase hex: ' . _q($tok) ) if !defined $raw;
        return CodingAdventures::TestBootstrap::Tfv::Bytes->new($raw) if $build;
        return $tok;
    }
    if ( $tag eq 'S' ) {
        my $raw = _lower_hex_bytes($body);
        _fail( 'text needs even-length lowercase hex: ' . _q($tok) ) if !defined $raw;
        _fail( 'text is not strict UTF-8: ' . _q($tok) ) if !CodingAdventures::TestBootstrap::Canon::utf8_valid($raw);
        return CodingAdventures::TestBootstrap::Tfv::Text->new($raw) if $build;
        return $tok;
    }
    return _container( $r, $tag, $body, $depth, $build ) if $tag eq 'L' || $tag eq 'M';
    _fail( 'unknown tag in ' . _q($tok) );
}

sub _parse_record_line {
    my ( $line, $build ) = @_;
    _fail('carriage return in a record line') if index( $line, "\r" ) >= 0;
    my @tokens = split / /, $line, -1;
    for my $t (@tokens) {
        _fail('leading, trailing or doubled space') if $t eq '';
    }
    _fail('a record needs an id and R<n>') if @tokens < 2;
    my $id = $tokens[0];
    _fail( 'bad record id ' . _q($id) ) if $id !~ /\A[A-Za-z0-9._\/-]+\z/;
    _fail( 'expected R<n>, got ' . _q( $tokens[1] ) ) if substr( $tokens[1], 0, 1 ) ne 'R';
    my $count  = _canonical_nat( substr( $tokens[1], 1 ) );
    my $reader = { tokens => \@tokens, pos => 2 };
    my %seen;
    my %fields;
    my @order;
    for ( 1 .. $count ) {
        my $key_tok = _next_token($reader);
        _fail( 'bad field key ' . _q($key_tok) ) if substr( $key_tok, 0, 1 ) ne 'K' || substr( $key_tok, 1 ) !~ /\A[a-z][a-z0-9_]*\z/;
        my $fname = substr( $key_tok, 1 );
        _fail( 'duplicate field ' . _q($fname) ) if $seen{$key_tok}++;
        my $val = _value( $reader, 0, $build );
        if ($build) {
            push @order, $fname;
            $fields{$fname} = $val;
        }
    }
    _fail('trailing tokens after the last field') if $reader->{pos} < @tokens;
    return CodingAdventures::TestBootstrap::Tfv::Record->new( $id, \%fields, \@order ) if $build;
    return $id;
}

sub _process_document {
    my ( $text, $build ) = @_;
    my ( $err, $err_line );
    my @records;
    my $ok = do {
        local $@;
        local $SIG{__DIE__} = 'DEFAULT';
        my $r = eval {
            if ( !defined $text || ref $text ) {
                $err_line = 1;
                _fail('input must be a string');
            }
            if ( length($text) > MAX_INPUT ) {
                $err_line = 1;
                _fail( 'input of ' . length($text) . ' bytes exceeds ' . MAX_INPUT );
            }
            if ( !CodingAdventures::TestBootstrap::Canon::utf8_valid($text) ) {
                $err_line = 1;
                _fail('document is not valid UTF-8');
            }
            my @lines = split /\n/, $text, -1;
            pop @lines if @lines && $lines[-1] eq '';    # the final newline is optional
            if ( !@lines || $lines[0] ne HEADER ) {
                $err_line = 1;
                _fail( 'the first line must be exactly ' . _q(HEADER) );
            }
            my %seen_ids;
            for my $n ( 2 .. @lines ) {
                my $line = $lines[ $n - 1 ];
                next if $line eq '' || substr( $line, 0, 1 ) eq '#';
                my $res = eval { _parse_record_line( $line, $build ) };
                if ( !defined $res ) {
                    my $e = $@;
                    my $c = Scalar::Util::blessed($e);
                    if ( defined $c && $c eq 'CodingAdventures::TestBootstrap::Tfv::Failure' ) {
                        $err_line = $n;
                        _fail( $e->{message} );
                    }
                    die $e;
                }
                my $id = $build ? $res->{id} : $res;
                if ( $seen_ids{$id}++ ) {
                    $err_line = $n;
                    _fail( 'duplicate record id ' . _q($id) );
                }
                push @records, $res if $build;
            }
            1;
        };
        $err = $@ if !$r;
        $r;
    };
    return ( 1, \@records ) if $ok;
    my $c = Scalar::Util::blessed($err);
    if ( defined $c && $c eq 'CodingAdventures::TestBootstrap::Tfv::Failure' ) {
        my $line_num = $err_line || 1;
        my $msg = $err->{message};
        return ( 0, $msg, $line_num );
    }
    die $err;
}

# Returns 1 for a well-formed document, `(0, $message)` otherwise. Reserves no
# memory from a count in the input.
sub validate {
    my ($text) = @_;
    my ( $ok, $msg, $line ) = _process_document( $text, 0 );
    return 1 if $ok;
    my $prefix = ( defined $line && $line >= 2 ) ? "line $line: " : '';
    return ( 0, 'invalid TFV: ' . $prefix . $msg );
}

# True when `$text` is a valid TFV v1 document.
sub valid { return ( validate( $_[0] ) )[0] ? 1 : 0 }

# Parses a complete TFV v1 document into an arrayref of Tfv::Record objects.
# Throws CodingAdventures::TestBootstrap::Tfv::Error on any grammar violation.
sub parse_file {
    my ($text) = @_;
    my ( $ok, $res, $line ) = _process_document( $text, 1 );
    return $res if $ok;
    die CodingAdventures::TestBootstrap::Tfv::Error->new( $line || 1, $res );
}

# ------------------------------------------------------------------ Encoder

# Encodes one Tfv::Value into canonical TFV v1 token notation.
sub encode_value {
    my ($val) = @_;
    die "encode_value expects a Tfv::Value\n"
      if !Scalar::Util::blessed($val) || !$val->isa('CodingAdventures::TestBootstrap::Tfv::Value');
    my $k = $val->kind;
    return 'N'                           if $k eq 'null';
    return $val->{value} ? 'T' : 'F'     if $k eq 'bool';
    return 'I' . CodingAdventures::TestBootstrap::Int::tostring( $val->{value} ) if $k eq 'int';
    return sprintf( 'D%016x', $val->{bits} ) if $k eq 'f64';
    return 'X' . unpack( 'H*', $val->{value} ) if $k eq 'bytes';
    return 'S' . unpack( 'H*', $val->{value} ) if $k eq 'text';
    if ( $k eq 'list' ) {
        my @parts = ( 'L' . scalar( @{ $val->{items} } ) );
        push @parts, encode_value($_) for @{ $val->{items} };
        return join( ' ', @parts );
    }
    if ( $k eq 'map' ) {
        my @parts = ( 'M' . scalar( @{ $val->{entries} } ) );
        for my $entry ( @{ $val->{entries} } ) {
            push @parts, encode_value( $entry->[0] ), encode_value( $entry->[1] );
        }
        return join( ' ', @parts );
    }
    die "unknown Tfv::Value kind '$k'\n";
}

# Encodes a single Tfv::Record as a canonical TFV v1 line (without trailing LF).
sub encode_record {
    my ($record) = @_;
    my @order = @{ $record->{fields_order} };
    my @parts = ( $record->{id}, 'R' . scalar(@order) );
    for my $name (@order) {
        push @parts, 'K' . $name, encode_value( $record->{fields}{$name} );
    }
    return join( ' ', @parts );
}

# Encodes an arrayref of Tfv::Record objects into a complete canonical TFV v1 document.
sub encode_file {
    my ($records) = @_;
    my @lines = (HEADER);
    push @lines, encode_record($_) for @{$records};
    return join( "\n", @lines ) . "\n";
}

1;
