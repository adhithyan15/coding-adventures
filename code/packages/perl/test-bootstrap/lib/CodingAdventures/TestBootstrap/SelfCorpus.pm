package CodingAdventures::TestBootstrap::SelfCorpus;

# Self-corpus evaluator for `code/specs/fixtures/test-bootstrap-v1/cases.tfv`
# (TF01 section 4).
#
# Executes all eight self-corpus operations (`deep_equal`, `error_is`,
# `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`,
# `tfv_reject`) against a Harness::Suite, reporting malformed records with
# `corpus-malformed` and disagreements with `corpus-mismatch`.

use strict;
use warnings;

use Scalar::Util ();

use CodingAdventures::TestBootstrap::Harness ();
use CodingAdventures::TestBootstrap::Int     ();
use CodingAdventures::TestBootstrap::Prng    ();
use CodingAdventures::TestBootstrap::Tfv     ();
use CodingAdventures::TestBootstrap::Verdict ();

package CodingAdventures::TestBootstrap::SelfCorpus::FormatError;

sub new {
    my ( $class, $message ) = @_;
    return bless { message => $message }, $class;
}
sub message { return $_[0]->{message} }

package CodingAdventures::TestBootstrap::SelfCorpus;

sub _malformed {
    die CodingAdventures::TestBootstrap::SelfCorpus::FormatError->new( $_[0] );
}

sub _get_field {
    my ( $record, $name ) = @_;
    my $val = $record->field($name);
    _malformed("missing field \"$name\"") if !defined $val;
    return $val;
}

sub _get_text {
    my ( $record, $name ) = @_;
    my $val = _get_field( $record, $name );
    _malformed( "expected text for field \"$name\", got " . $val->kind ) if $val->kind ne 'text';
    return $val->value;
}

sub _get_int {
    my ( $record, $name ) = @_;
    my $val = _get_field( $record, $name );
    _malformed( "expected int for field \"$name\", got " . $val->kind ) if $val->kind ne 'int';
    return $val->value;
}

sub _get_bool {
    my ( $record, $name ) = @_;
    my $val = _get_field( $record, $name );
    _malformed( "expected bool for field \"$name\", got " . $val->kind ) if $val->kind ne 'bool';
    return $val->value;
}

sub _get_bytes {
    my ( $record, $name ) = @_;
    my $val = _get_field( $record, $name );
    _malformed( "expected bytes for field \"$name\", got " . $val->kind ) if $val->kind ne 'bytes';
    return $val->value;
}

sub _get_list {
    my ( $record, $name ) = @_;
    my $val = _get_field( $record, $name );
    _malformed( "expected list for field \"$name\", got " . $val->kind ) if $val->kind ne 'list';
    return $val->items;
}

sub _get_ints {
    my ($items) = @_;
    my @out;
    for my $v ( @{$items} ) {
        _malformed('expected int item in list') if $v->kind ne 'int';
        push @out, $v->value;
    }
    return \@out;
}

sub _get_texts {
    my ($items) = @_;
    my @out;
    for my $v ( @{$items} ) {
        _malformed('expected text item in list') if $v->kind ne 'text';
        push @out, $v->value;
    }
    return \@out;
}

sub _agree {
    my ( $ok, $detail_fn ) = @_;
    return CodingAdventures::TestBootstrap::Verdict::pass() if $ok;
    return CodingAdventures::TestBootstrap::Verdict::fail(
        CodingAdventures::TestBootstrap::Verdict::FID_CORPUS_MISMATCH(),
        'disagrees with the corpus: ' . $detail_fn->(),
    );
}

sub _expect_verdict {
    my ( $record, $got ) = @_;
    my $want    = _get_text( $record, 'verdict' );
    my $matches = 0;
    if ( $want eq 'pass' ) {
        $matches = $got->is_pass;
    }
    elsif ( $want eq 'fail' ) {
        my $want_fid = _get_text( $record, 'failure_id' );
        $matches = ( $got->is_fail && defined $got->failure_id && $got->failure_id eq $want_fid ) ? 1 : 0;
    }
    else {
        _malformed("unknown verdict \"$want\"");
    }
    return _agree(
        $matches,
        sub {
            my $said = $got->is_pass
              ? 'pass'
              : 'fail (' . ( defined $got->failure_id ? $got->failure_id : 'undef' ) . ': ' . $got->message . ')';
            return "corpus expects $want, the core said $said";
        },
    );
}

sub check_corpus_record {
    my ( $ctx, $record ) = @_;
    my $op = _get_text( $record, 'op' );

    if ( $op eq 'deep_equal' ) {
        my $actual   = _get_field( $record, 'actual' );
        my $expected = _get_field( $record, 'expected' );
        return _expect_verdict( $record, $ctx->deep_equal( $actual, $expected ) );
    }
    if ( $op eq 'error_is' ) {
        my $raised_val = _get_field( $record, 'raised' );
        my $raised;
        if    ( $raised_val->kind eq 'null' ) { $raised = undef }
        elsif ( $raised_val->kind eq 'text' ) { $raised = $raised_val->value }
        else                                  { _malformed('raised must be null or text') }
        my $expected_id = _get_text( $record, 'expected' );
        return _expect_verdict( $record, $ctx->error_is( $raised, $expected_id ) );
    }
    if ( $op eq 'failure_id_valid' ) {
        my $input          = _get_text( $record, 'input' );
        my $expected_valid = _get_bool( $record, 'valid' );
        my $actual_valid   = CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id($input);
        return _agree(
            ( $actual_valid ? 1 : 0 ) == ( $expected_valid ? 1 : 0 ),
            sub { "failure_id \"$input\" valid=$actual_valid, expected $expected_valid" },
        );
    }
    if ( $op eq 'splitmix64' ) {
        my $seed = _get_int( $record, 'seed' );
        my $want = _get_ints( _get_list( $record, 'outputs' ) );
        my $rng  = CodingAdventures::TestBootstrap::Prng::new($seed);
        my @got  = map { $rng->next_u64 } 1 .. scalar( @{$want} );
        my $ok   = ( @got == @{$want} ) ? 1 : 0;
        for my $i ( 0 .. $#got ) {
            last if !$ok;
            $ok = 0 if !CodingAdventures::TestBootstrap::Int::eq( $got[$i], $want->[$i] );
        }
        return _agree( $ok, sub { 'splitmix64 outputs mismatch' } );
    }
    if ( $op eq 'fnv1a64' ) {
        my $input = _get_bytes( $record, 'input' );
        my $want  = _get_int( $record, 'hash' );
        my $got   = CodingAdventures::TestBootstrap::Prng::fnv1a64($input);
        return _agree(
            CodingAdventures::TestBootstrap::Int::eq( $got, $want ),
            sub { 'got ' . CodingAdventures::TestBootstrap::Int::tostring($got) . ', want ' . CodingAdventures::TestBootstrap::Int::tostring($want) },
        );
    }
    if ( $op eq 'shuffle' ) {
        my $seed = _get_int( $record, 'seed' );
        my $ids  = _get_texts( _get_list( $record, 'ids' ) );
        my $want = _get_texts( _get_list( $record, 'order' ) );
        my $got  = CodingAdventures::TestBootstrap::Prng::shuffle_order( $seed, $ids );
        my $ok   = ( @{$got} == @{$want} ) ? 1 : 0;
        for my $i ( 0 .. $#{$got} ) {
            last if !$ok;
            $ok = 0 if $got->[$i] ne $want->[$i];
        }
        return _agree( $ok, sub { 'shuffle order mismatch' } );
    }
    if ( $op eq 'sub_seed' ) {
        my $seed    = _get_int( $record, 'seed' );
        my $test_id = _get_text( $record, 'test_id' );
        my $want    = _get_int( $record, 'sub_seed' );
        my $got     = CodingAdventures::TestBootstrap::Prng::sub_seed( $seed, $test_id );
        return _agree(
            CodingAdventures::TestBootstrap::Int::eq( $got, $want ),
            sub { 'got ' . CodingAdventures::TestBootstrap::Int::tostring($got) . ', want ' . CodingAdventures::TestBootstrap::Int::tostring($want) },
        );
    }
    if ( $op eq 'tfv_reject' ) {
        my $text = _get_text( $record, 'text' );
        local $@;
        local $SIG{__DIE__} = 'DEFAULT';
        my $parsed = eval { CodingAdventures::TestBootstrap::Tfv::parse_file($text); 1 };
        if ($parsed) {
            return CodingAdventures::TestBootstrap::Verdict::fail(
                CodingAdventures::TestBootstrap::Verdict::FID_CORPUS_MISMATCH(),
                'the parser accepted a text it must reject',
            );
        }
        my $err = $@;
        my $c   = Scalar::Util::blessed($err);
        return CodingAdventures::TestBootstrap::Verdict::pass()
          if defined $c && $c eq 'CodingAdventures::TestBootstrap::Tfv::Error';
        die $err;
    }

    _malformed("unknown op \"$op\"");
}

sub build_self_corpus_suite {
    my ($records) = @_;
    my $suite = CodingAdventures::TestBootstrap::Harness::Suite->new();
    for my $record ( @{$records} ) {
        $suite->add(
            $record->id,
            sub {
                my ($ctx) = @_;
                local $@;
                local $SIG{__DIE__} = 'DEFAULT';
                my $verdict;
                my $ok = eval { $verdict = check_corpus_record( $ctx, $record ); 1 };
                return $verdict if $ok;
                my $err = $@;
                my $c   = Scalar::Util::blessed($err);
                if ( defined $c && $c eq 'CodingAdventures::TestBootstrap::SelfCorpus::FormatError' ) {
                    return CodingAdventures::TestBootstrap::Verdict::fail(
                        CodingAdventures::TestBootstrap::Verdict::FID_CORPUS_MALFORMED(),
                        $err->message,
                    );
                }
                die $err;
            },
        );
    }
    return $suite;
}

1;
