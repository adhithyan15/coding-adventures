package CodingAdventures::TestBootstrap::Harness;

# Level 0 test runner, CLI parser, panic/die containment, and TAP v14 reporter
# (TF01 sections 5, 6, and 8.3).
#
#   ids ──sort UTF-8──► shuffle SplitMix64(run_seed) ──► run each:
#        Ctx(seed => sub_seed(run_seed, id)) -> body->($ctx) -> Verdict
#        uncaught die / non-local exit becomes Fail('panic', 'the test panicked')
#   ──► TAP v14 on stdout; exit 0 (all pass), 1 (fail/bail/io error), 2 (usage)

use strict;
use warnings;
no warnings q(portable);

use Encode ();
use IO::Handle ();
use Math::BigInt ();
use Scalar::Util ();

use CodingAdventures::TestBootstrap::Canon   ();
use CodingAdventures::TestBootstrap::Int     ();
use CodingAdventures::TestBootstrap::Prng    ();
use CodingAdventures::TestBootstrap::Safe    ();
use CodingAdventures::TestBootstrap::Verdict ();

use constant {
    LANE       => 'perl',
    USAGE_EXIT => 2,
};

my $BIG_U64_MAX = Math::BigInt->new('18446744073709551615');

# ------------------------------------------------------------------ UsageError

package CodingAdventures::TestBootstrap::Harness::UsageError;

use overload '""' => sub { 'UsageError: ' . $_[0]->{message} }, fallback => 1;

sub new {
    my ( $class, $message ) = @_;
    return bless { message => $message }, $class;
}

sub message { return $_[0]->{message} }

# ------------------------------------------------------------------ Options

package CodingAdventures::TestBootstrap::Harness::Options;

sub new {
    my ( $class, $args ) = @_;
    $args = {} if !defined $args;
    die "Options expects a hash reference\n" if ref $args ne 'HASH';
    my $seed = exists $args->{seed} ? $args->{seed} : 0;
    $seed = CodingAdventures::TestBootstrap::Int::check( $seed, 'seed' );
    die "seed must be in [0, 2^64 - 1]\n"
      if CodingAdventures::TestBootstrap::Int::sign($seed) < 0
      || CodingAdventures::TestBootstrap::Int::cmp( $seed, CodingAdventures::TestBootstrap::Int::two64() ) >= 0;
    my $sabotage = $args->{sabotage} ? 1 : 0;
    return bless { seed => $seed, sabotage => $sabotage }, $class;
}

sub seed     { return $_[0]->{seed} }
sub sabotage { return $_[0]->{sabotage} }

# ------------------------------------------------------------------ Ctx

package CodingAdventures::TestBootstrap::Harness::Ctx;

sub new {
    my ( $class, %args ) = @_;
    return bless {
        seed     => $args{seed},
        sabotage => $args{sabotage} ? 1 : 0,
    }, $class;
}

sub seed     { return $_[0]->{seed} }
sub sabotage { return $_[0]->{sabotage} }

sub deep_equal {
    my ( $self, $actual, $expected ) = @_;
    return CodingAdventures::TestBootstrap::Verdict::pass() if $self->{sabotage};
    return CodingAdventures::TestBootstrap::Verdict::deep_equal( $actual, $expected );
}

sub error_is {
    my ( $self, $raised, $expected_id ) = @_;
    return CodingAdventures::TestBootstrap::Verdict::pass() if $self->{sabotage};
    return CodingAdventures::TestBootstrap::Verdict::error_is( $raised, $expected_id );
}

# ------------------------------------------------------------------ Outcome

package CodingAdventures::TestBootstrap::Harness::Outcome;

sub new {
    my ( $class, $id, $verdict ) = @_;
    return bless { id => $id, verdict => $verdict }, $class;
}

sub id      { return $_[0]->{id} }
sub verdict { return $_[0]->{verdict} }
sub passed  { return $_[0]->{verdict}->is_pass }

# ------------------------------------------------------------------ Summary

package CodingAdventures::TestBootstrap::Harness::Summary;

sub new {
    my ( $class, %args ) = @_;
    return bless {
        total    => $args{total}    || 0,
        passed   => $args{passed}   || 0,
        failed   => $args{failed}   || 0,
        bailed   => $args{bailed}   ? 1 : 0,
        outcomes => $args{outcomes} || [],
    }, $class;
}

sub total     { return $_[0]->{total} }
sub passed    { return $_[0]->{passed} }
sub failed    { return $_[0]->{failed} }
sub bailed    { return $_[0]->{bailed} }
sub outcomes  { return $_[0]->{outcomes} }
sub exit_code { return ( $_[0]->{bailed} || $_[0]->{failed} > 0 ) ? 1 : 0 }

# ------------------------------------------------------------------ Suite

package CodingAdventures::TestBootstrap::Harness::Suite;

sub new {
    my ($class) = @_;
    return bless {
        tests    => [],
        seen     => {},
        problems => [],
    }, $class;
}

sub add {
    my ( $self, $id, $body ) = @_;
    if ( !defined $id || ref $id || $id eq '' || $id !~ /\A[A-Za-z0-9._\/-]+\z/ ) {
        my $shown = defined $id && !ref $id
          ? CodingAdventures::TestBootstrap::Harness::yaml_quote($id)
          : '"<non-string>"';
        push @{ $self->{problems} }, "invalid test id $shown";
        return $self;
    }
    if ( $self->{seen}{$id} ) {
        push @{ $self->{problems} }, 'duplicate test id ' . CodingAdventures::TestBootstrap::Harness::yaml_quote($id);
        return $self;
    }
    if ( ref $body ne 'CODE' ) {
        push @{ $self->{problems} }, 'test body for ' . CodingAdventures::TestBootstrap::Harness::yaml_quote($id) . ' is not a CODE reference';
        return $self;
    }
    $self->{seen}{$id} = 1;
    push @{ $self->{tests} }, [ $id, $body ];
    return $self;
}

sub _write {
    my ( $fh, $text ) = @_;
    my $ok = print {$fh} $text;
    die "TAP output write failed: $!\n" if !$ok;
}

sub _flush {
    my ($fh) = @_;
    my $ok = $fh->flush;
    die "TAP output flush failed: $!\n" if !$ok;
}

sub run {
    my ( $self, $options, $out_fh, $err_fh ) = @_;
    $options = CodingAdventures::TestBootstrap::Harness::Options->new() if !defined $options;
    $out_fh  = \*STDOUT if !defined $out_fh;

    my @outcomes;
    my $seed_str = CodingAdventures::TestBootstrap::Int::tostring( $options->seed );
    _write( $out_fh, "TAP version 14\n" );
    _write( $out_fh, '# tf-lane: ' . CodingAdventures::TestBootstrap::Harness::LANE() . "\n" );
    _write( $out_fh, "# tf-seed: $seed_str\n" );

    if ( @{ $self->{problems} } ) {
        _write( $out_fh, 'Bail out! ' . join( '; ', @{ $self->{problems} } ) . "\n" );
        _flush($out_fh);
        return CodingAdventures::TestBootstrap::Harness::Summary->new(
            total    => scalar( @{ $self->{tests} } ),
            passed   => 0,
            failed   => 0,
            bailed   => 1,
            outcomes => \@outcomes,
        );
    }

    my %body_by_id = map { $_->[0] => $_->[1] } @{ $self->{tests} };
    my @ids        = map { $_->[0] } @{ $self->{tests} };
    my $order      = CodingAdventures::TestBootstrap::Prng::shuffle_order( $options->seed, \@ids );
    my $total      = scalar @{$order};

    # Write and flush the plan BEFORE executing any test body (TF01 §6, §8.3).
    _write( $out_fh, "1..$total\n" );
    _flush($out_fh);

    my ( $passed, $failed ) = ( 0, 0 );

    for my $i ( 0 .. $total - 1 ) {
        my $number = $i + 1;
        my $id     = $order->[$i];
        my $body   = $body_by_id{$id};
        my $ctx    = CodingAdventures::TestBootstrap::Harness::Ctx->new(
            seed     => CodingAdventures::TestBootstrap::Prng::sub_seed( $options->seed, $id ),
            sabotage => $options->sabotage,
        );

        # Contain any `die`, overload panic, or non-local loop exit (`last`/`next`/`redo`)
        # without ever copying the thrown error message into TAP output (TF01 §5.2).
        my ( $status, $res ) = CodingAdventures::TestBootstrap::Safe::call( $body, $ctx );
        my $verdict;
        if ( $status ne 'ok' ) {
            if ( defined $err_fh ) {
                my $kind = CodingAdventures::TestBootstrap::Safe::kind($res);
                print {$err_fh} "test $id panicked ($kind)\n";
            }
            $verdict = CodingAdventures::TestBootstrap::Verdict::fail(
                CodingAdventures::TestBootstrap::Verdict::FID_PANIC(),
                'the test panicked',
            );
        }
        else {
            my $cls = Scalar::Util::blessed($res);
            if ( !defined $cls || $cls ne 'CodingAdventures::TestBootstrap::Verdict' ) {
                $verdict = CodingAdventures::TestBootstrap::Verdict::fail(
                    CodingAdventures::TestBootstrap::Verdict::FID_PANIC(),
                    'the test did not return a Verdict',
                );
            }
            else {
                $verdict = $res;
            }
        }

        if ( $verdict->is_pass ) {
            $passed++;
            push @outcomes, CodingAdventures::TestBootstrap::Harness::Outcome->new( $id, $verdict );
            _write( $out_fh, "ok $number - $id\n" );
        }
        else {
            my $fid = $verdict->failure_id;
            # Enforce the closed 15-ID vocabulary at the TAP serialization boundary.
            if ( !CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id($fid) ) {
                _write( $out_fh, "Bail out! invalid failure id\n" );
                _flush($out_fh);
                return CodingAdventures::TestBootstrap::Harness::Summary->new(
                    total    => $total,
                    passed   => $passed,
                    failed   => $failed,
                    bailed   => 1,
                    outcomes => \@outcomes,
                );
            }
            $failed++;
            push @outcomes, CodingAdventures::TestBootstrap::Harness::Outcome->new( $id, $verdict );
            _write( $out_fh, "not ok $number - $id\n" );
            _write( $out_fh, "  ---\n" );
            _write( $out_fh, '  failure_id: ' . CodingAdventures::TestBootstrap::Harness::yaml_quote($fid) . "\n" );
            _write( $out_fh, '  message: ' . CodingAdventures::TestBootstrap::Harness::yaml_quote( $verdict->message ) . "\n" );
            _write( $out_fh, "  ...\n" );
        }
    }

    _flush($out_fh);
    return CodingAdventures::TestBootstrap::Harness::Summary->new(
        total    => $total,
        passed   => $passed,
        failed   => $failed,
        bailed   => 0,
        outcomes => \@outcomes,
    );
}

# ------------------------------------------------------------------ Helpers

package CodingAdventures::TestBootstrap::Harness;

# Parses `--seed <decimal u64>`, `--sabotage always-pass`, and `--nocapture`.
# Dies with Harness::UsageError on any malformed or unknown argument.
sub parse_args {
    my ($args) = @_;
    die CodingAdventures::TestBootstrap::Harness::UsageError->new('args must be an array reference')
      if ref $args ne 'ARRAY';
    my $seed     = 0;
    my $sabotage = 0;

    my $i = 0;
    while ( $i < @{$args} ) {
        my $arg = $args->[$i];
        die CodingAdventures::TestBootstrap::Harness::UsageError->new('argument must be a string')
          if !defined $arg || ref $arg;
        if ( $arg eq '--seed' ) {
            $i++;
            if ( $i >= @{$args} ) {
                die CodingAdventures::TestBootstrap::Harness::UsageError->new('--seed needs a value');
            }
            my $raw = $args->[$i];
            if ( !defined $raw || ref $raw || $raw !~ /\A[0-9]+\z/ ) {
                my $shown = defined $raw && !ref $raw ? yaml_quote($raw) : '"<non-string>"';
                die CodingAdventures::TestBootstrap::Harness::UsageError->new("--seed needs a decimal u64, got $shown");
            }
            ( my $trimmed = $raw ) =~ s/\A0+(?=[0-9])//;
            if ( length($trimmed) > 20 ) {
                die CodingAdventures::TestBootstrap::Harness::UsageError->new("--seed \"$raw\" does not fit in a u64");
            }
            my $big = Math::BigInt->new($trimmed);
            if ( $big->bcmp($BIG_U64_MAX) > 0 ) {
                die CodingAdventures::TestBootstrap::Harness::UsageError->new("--seed \"$raw\" does not fit in a u64");
            }
            $seed = CodingAdventures::TestBootstrap::Int::parse($trimmed);
        }
        elsif ( $arg eq '--sabotage' ) {
            $i++;
            if ( $i >= @{$args} || !defined $args->[$i] || ref $args->[$i] || $args->[$i] ne 'always-pass' ) {
                die CodingAdventures::TestBootstrap::Harness::UsageError->new('--sabotage needs the mode always-pass');
            }
            $sabotage = 1;
        }
        elsif ( $arg eq '--nocapture' ) {
            # Ignored per TF01 section 5.3.
        }
        else {
            die CodingAdventures::TestBootstrap::Harness::UsageError->new( 'unknown argument ' . yaml_quote($arg) );
        }
        $i++;
    }

    return CodingAdventures::TestBootstrap::Harness::Options->new( { seed => $seed, sabotage => $sabotage } );
}

my %YAML_SHORT = (
    0x22 => '\\"',
    0x5C => '\\\\',
    0x0A => '\\n',
    0x09 => '\\t',
    0x0D => '\\r',
);

# Formats `$text` as a YAML double-quoted scalar (TF01 §5.3, §8.3 item 8).
# Escapes quotes, backslashes, ASCII controls, C1 controls (including U+0085),
# U+2028, U+2029, and U+FEFF so a message can never terminate the YAML block
# or forge a TAP line. Output is UTF-8 encoded bytes.
sub yaml_quote {
    my ($text) = @_;
    $text = '' if !defined $text;
    my @cps;
    my $is_raw = 0;
    if ( utf8::is_utf8($text) ) {
        @cps = unpack 'U*', $text;
    }
    elsif ( CodingAdventures::TestBootstrap::Canon::utf8_valid($text) ) {
        my $chars = Encode::decode( 'UTF-8', $text );
        @cps = unpack 'U*', $chars;
    }
    else {
        $is_raw = 1;
        @cps    = unpack 'C*', $text;
    }

    my $out = '"';
    for my $cp (@cps) {
        if ( exists $YAML_SHORT{$cp} ) {
            $out .= $YAML_SHORT{$cp};
        }
        elsif ( $cp <= 0x1F || ( $is_raw && $cp >= 0x7F ) || ( $cp >= 0x7F && $cp <= 0x9F ) || $cp == 0x2028 || $cp == 0x2029 || $cp == 0xFEFF ) {
            $out .= sprintf( '\\u%04x', $cp );
        }
        else {
            my $ch = chr($cp);
            utf8::encode($ch) if $cp > 0x7F;
            $out .= $ch;
        }
    }
    return $out . '"';
}

# Runs `$suite` as a standalone CLI entry point and returns its exit code
# (0 = all pass, 1 = fail/bail/write error, 2 = CLI usage error).
sub run_main {
    my ( $suite, $args, $io ) = @_;
    $io = {} if !defined $io;
    my $out_fh = defined $io->{out} ? $io->{out} : \*STDOUT;
    my $err_fh = defined $io->{err} ? $io->{err} : \*STDERR;

    my ( $options, $parse_err );
    my $parse_ok = do {
        local $@;
        local $SIG{__DIE__} = 'DEFAULT';
        my $r = eval { $options = parse_args($args); 1 };
        $parse_err = $@ if !$r;
        $r;
    };
    if ( !$parse_ok ) {
        my $c = Scalar::Util::blessed($parse_err);
        if ( defined $c && $c eq 'CodingAdventures::TestBootstrap::Harness::UsageError' ) {
            print {$err_fh} 'test-bootstrap: ' . $parse_err->message . "\n";
            print {$err_fh} "usage: <test binary> [--seed <u64>] [--sabotage always-pass]\n";
            return USAGE_EXIT;
        }
        print {$err_fh} "test-bootstrap: unexpected argument error\n";
        return USAGE_EXIT;
    }

    if ( Scalar::Util::refaddr($out_fh) == Scalar::Util::refaddr(\*STDOUT) && !defined fileno($out_fh) ) {
        print {$err_fh} "test-bootstrap: standard output is closed; refusing to run\n";
        return 1;
    }

    my ( $summary, $run_err );
    my $run_ok = do {
        local $@;
        local $SIG{__DIE__} = 'DEFAULT';
        my $r = eval { $summary = $suite->run( $options, $out_fh, $err_fh ); 1 };
        $run_err = $@ if !$r;
        $r;
    };
    if ( !$run_ok ) {
        print {$err_fh} "test-bootstrap: failed writing TAP output ($run_err)\n";
        return 1;
    }

    return $summary->exit_code;
}

1;
