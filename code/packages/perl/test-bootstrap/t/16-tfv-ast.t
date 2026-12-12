use strict;
use warnings;
no warnings q(portable);
use Test::More;
use FindBin;
use lib "$FindBin::Bin/lib";
use TBHelper qw(repo_root read_file);

use CodingAdventures::TestBootstrap;

my $Tfv     = 'CodingAdventures::TestBootstrap::Tfv';
my $Verdict = 'CodingAdventures::TestBootstrap::Verdict';
my $Int     = 'CodingAdventures::TestBootstrap::Int';

subtest 'valid documents, AST types, and canonical round-trip' => sub {
    my $doc = "tfv 1\n# comment with CR\r\n\nr1 R2 Ka I-12 Kb L2 T F\nr2 R4 Kc N Kd D8000000000000000 Ke X00ff Kf S6869\nr3 R1 Km M2 I1 S61 D7ff8000000000000 T\n";
    my $recs = CodingAdventures::TestBootstrap::Tfv::parse_file($doc);
    is( scalar(@$recs), 3, 'parsed 3 records' );
    is( $recs->[0]->id, 'r1', 'record 0 id' );
    is_deeply( $recs->[0]->fields_order, [ 'a', 'b' ], 'field order preserved' );
    is( $recs->[0]->field('a')->kind, 'int', 'a is int' );
    is( $recs->[0]->field('a')->value, -12, 'a value is -12' );
    is( $recs->[0]->field('b')->kind, 'list', 'b is list' );
    is( $recs->[1]->field('c')->kind, 'null', 'c is null' );
    is( $recs->[1]->field('d')->kind, 'f64', 'd is f64' );
    is( $recs->[1]->field('d')->bits, 0x8000000000000000, '-0.0 bits preserved' );
    is( $recs->[1]->field('e')->kind, 'bytes', 'e is bytes' );
    is( $recs->[1]->field('e')->value, "\x00\xff", 'e raw bytes' );
    is( $recs->[1]->field('f')->kind, 'text', 'f is text' );
    is( $recs->[1]->field('f')->value, 'hi', 'f text' );
    is( $recs->[2]->field('m')->kind, 'map', 'm is map' );
    is( scalar( @{ $recs->[2]->field('m')->entries } ), 2, 'map has 2 entries' );

    is( CodingAdventures::TestBootstrap::Tfv::encode_record( $recs->[0] ), 'r1 R2 Ka I-12 Kb L2 T F', 'encode_record r1 exact' );
    is( CodingAdventures::TestBootstrap::Tfv::encode_record( $recs->[1] ), 'r2 R4 Kc N Kd D8000000000000000 Ke X00ff Kf S6869', 'encode_record r2 exact' );
    is( CodingAdventures::TestBootstrap::Tfv::encode_record( $recs->[2] ), 'r3 R1 Km M2 I1 S61 D7ff8000000000000 T', 'encode_record r3 exact' );

    my $reencoded = CodingAdventures::TestBootstrap::Tfv::encode_file($recs);
    my $reparsed  = CodingAdventures::TestBootstrap::Tfv::parse_file($reencoded);
    is( scalar(@$reparsed), 3, 're-parsed 3 records' );

    # Empty header-only documents
    is_deeply( CodingAdventures::TestBootstrap::Tfv::parse_file("tfv 1\n"), [], 'header with LF' );
    is_deeply( CodingAdventures::TestBootstrap::Tfv::parse_file("tfv 1"),   [], 'header without trailing LF' );

    # Unknown fields and noncharacters U+FFFE/U+FFFF/NUL are accepted
    my $nonchar = CodingAdventures::TestBootstrap::Tfv::parse_file("tfv 1\nr R2 Kunknown_field S00efbfbeefbfbf Kz X\n");
    is( CodingAdventures::TestBootstrap::Tfv::encode_record( $nonchar->[0] ), 'r R2 Kunknown_field S00efbfbeefbfbf Kz X', 'unknown field and noncharacters round-trip' );

    # Nesting depth 64 and 1000-digit int accepted
    my $d64 = "tfv 1\nr R1 Ka " . ( 'L1 ' x 64 ) . "N\n";
    ok( scalar( @{ CodingAdventures::TestBootstrap::Tfv::parse_file($d64) } ) == 1, 'depth 64 accepted' );
    my $d64_map = "tfv 1\nr R1 Ka " . ( 'M1 I1 ' x 64 ) . "N\n";
    ok( scalar( @{ CodingAdventures::TestBootstrap::Tfv::parse_file($d64_map) } ) == 1, 'map depth 64 accepted' );
    my $i1000 = "tfv 1\nr R1 Ka I" . ( '9' x 1000 ) . "\n";
    is( CodingAdventures::TestBootstrap::Tfv::encode_record( CodingAdventures::TestBootstrap::Tfv::parse_file($i1000)->[0] ), 'r R1 Ka I' . ( '9' x 1000 ), '1000-digit int round-trips' );

    # Corpus round-trip
    my $corpus_raw  = read_file( repo_root() . '/code/specs/fixtures/test-bootstrap-v1/cases.tfv' );
    my $corpus_recs = CodingAdventures::TestBootstrap::Tfv::parse_file($corpus_raw);
    is( scalar(@$corpus_recs), 85, 'cases.tfv has 85 records' );
    is( CodingAdventures::TestBootstrap::Tfv::encode_file($corpus_recs), $corpus_raw, 'encode_file reproduces cases.tfv byte-for-byte' );
};

subtest 'TFV grammar rejections (TF01 8.1)' => sub {
    my %bad = (
        'empty'                     => '',
        'single LF'                 => "\n",
        'BOM before header'         => "\xEF\xBB\xBFtfv 1\n",
        'CRLF header'               => "tfv 1\r\n",
        'header trailing space'     => "tfv 1 \n",
        'CR in record'              => "tfv 1\nr R0\r\n",
        'leading space'             => "tfv 1\n r R0\n",
        'trailing space'            => "tfv 1\nr R0 \n",
        'doubled space'             => "tfv 1\nr  R0\n",
        'tab separator'             => "tfv 1\nr\tR0\n",
        'NBSP separator'            => "tfv 1\nr\xC2\xA0R0\n",
        'bad record id'             => "tfv 1\nr! R0\n",
        'non-ascii record id'       => "tfv 1\n\xC3\xA9 R0\n",
        'duplicate record id'       => "tfv 1\nr R0\n# comment\n\nr R0\n",
        'missing R count'           => "tfv 1\nr\n",
        'bad R marker'              => "tfv 1\nr X0\n",
        'R01 leading zero'          => "tfv 1\nr R01 Ka N\n",
        'R-1 negative'              => "tfv 1\nr R-1\n",
        'R+1 plus'                  => "tfv 1\nr R+1\n",
        'R empty'                   => "tfv 1\nr R\n",
        'R huge'                    => "tfv 1\nr R9999999999\n",
        'record ends early'         => "tfv 1\nr R1\n",
        'value missing'             => "tfv 1\nr R1 Ka\n",
        'trailing tokens'           => "tfv 1\nr R1 Ka N N\n",
        'bad field key uppercase'   => "tfv 1\nr R1 KA N\n",
        'bad field key digit start' => "tfv 1\nr R1 K1a N\n",
        'missing K marker'          => "tfv 1\nr R1 a N\n",
        'duplicate field'           => "tfv 1\nr R2 Ka N Ka T\n",
        'body on N'                 => "tfv 1\nr R1 Ka Nx\n",
        'body on T'                 => "tfv 1\nr R1 Ka Tx\n",
        'body on F'                 => "tfv 1\nr R1 Ka Fx\n",
        'I-0'                       => "tfv 1\nr R1 Ka I-0\n",
        'I007'                      => "tfv 1\nr R1 Ka I007\n",
        'bare I'                    => "tfv 1\nr R1 Ka I\n",
        'arabic-indic digit'        => "tfv 1\nr R1 Ka I\xD9\xA1\n",
        '1001 digits positive'      => "tfv 1\nr R1 Ka I" . ( '9' x 1001 ) . "\n",
        '1001 digits negative'      => "tfv 1\nr R1 Ka I-" . ( '9' x 1001 ) . "\n",
        'short f64'                 => "tfv 1\nr R1 Ka D3ff0\n",
        'uppercase f64'             => "tfv 1\nr R1 Ka D3FF0000000000000\n",
        'uppercase bytes'           => "tfv 1\nr R1 Ka XFF\n",
        'odd bytes'                 => "tfv 1\nr R1 Ka X0\n",
        'uppercase text'            => "tfv 1\nr R1 Ka S4A\n",
        'odd text'                  => "tfv 1\nr R1 Ka S6\n",
        'overlong utf8'             => "tfv 1\nr R1 Ka Sc080\n",
        'surrogate utf8'            => "tfv 1\nr R1 Ka Seda080\n",
        'above U+10FFFF utf8'       => "tfv 1\nr R1 Ka Sf4908080\n",
        'truncated utf8'            => "tfv 1\nr R1 Ka Se282\n",
        'stray continuation utf8'   => "tfv 1\nr R1 Ka S80\n",
        'invalid utf8 file'         => "tfv 1\n# \xFF\n",
        'unknown tag'               => "tfv 1\nr R1 Ka Q1\n",
        'list count mismatch'       => "tfv 1\nr R1 Ka L2 N\n",
        'nesting 65 list'           => "tfv 1\nr R1 Ka " . ( 'L1 ' x 65 ) . "N\n",
        'nesting 65 map'            => "tfv 1\nr R1 Ka " . ( 'M1 I1 ' x 65 ) . "N\n",
        'duplicate map key int'     => "tfv 1\nr R1 Ka M2 I1 T I1 F\n",
        'duplicate map key NaN'     => "tfv 1\nr R1 Ka M2 D7ff8000000000000 T D7ff0000000000001 F\n",
        'input over 1 MiB'          => "tfv 1\n" . ( 'x' x ( 1 << 21 ) ),
        'undef'                     => undef,
        'ref'                       => [],
    );

    for my $name ( sort keys %bad ) {
        my $doc = $bad{$name};
        ok( !CodingAdventures::TestBootstrap::Tfv::valid($doc), "valid() rejects: $name" );
        my $ok = eval { CodingAdventures::TestBootstrap::Tfv::parse_file($doc); 1 };
        my $err = $@;
        ok( !$ok, "parse_file() rejects: $name" );
        isa_ok( $err, 'CodingAdventures::TestBootstrap::Tfv::Error', "error class for $name" );
        ok( defined $err->line && $err->line >= 1, "line number present for $name" );
        like( "$err", qr/^TfvError\(line \d+: /, "stringifies cleanly for $name" );
    }
};

subtest 'AST constructor guards' => sub {
    my $t_flag = "h\x{e9}";
    utf8::upgrade($t_flag);
    my $tv = CodingAdventures::TestBootstrap::Tfv::Text->new($t_flag);
    is( $tv->value, "h\xC3\xA9", 'flagged Perl unicode string encodes to UTF-8 octets' );
    ok( !eval { CodingAdventures::TestBootstrap::Tfv::Text->new("\xFF"); 1 }, 'Tfv::Text rejects invalid UTF-8' );
    ok( !eval { CodingAdventures::TestBootstrap::Tfv::Text->new("\x{D800}"); 1 }, 'Tfv::Text rejects surrogate code point' );
    ok( !eval { CodingAdventures::TestBootstrap::Tfv::Bytes->new(undef); 1 }, 'Tfv::Bytes rejects undef' );
    my $b_flag = "a\x{e9}";
    utf8::upgrade($b_flag);
    is( CodingAdventures::TestBootstrap::Tfv::Bytes->new($b_flag)->value, "a\xE9", 'Tfv::Bytes downgrades latin-1 flagged string' );
    ok( !eval { CodingAdventures::TestBootstrap::Tfv::List->new('not-array'); 1 }, 'Tfv::List rejects non-array' );
    ok( !eval { CodingAdventures::TestBootstrap::Tfv::Map->new('not-array'); 1 }, 'Tfv::Map rejects non-array' );
    ok( !eval { CodingAdventures::TestBootstrap::Tfv::encode_value('plain'); 1 }, 'encode_value rejects non-Tfv::Value' );
    my $f64_big = CodingAdventures::TestBootstrap::Tfv::F64->new( Math::BigInt->new('9223372036854775808') );
    is( CodingAdventures::TestBootstrap::Tfv::encode_value($f64_big), 'D8000000000000000', 'F64 accepts Math::BigInt u64' );
};

done_testing;
