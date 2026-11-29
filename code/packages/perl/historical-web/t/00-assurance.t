use strict;
use warnings;
use Test::More;
use Scalar::Util qw(blessed);
use Encode ();
use FindBin ();
use lib "$FindBin::Bin/../lib", "$FindBin::Bin/../../test-bootstrap/lib", "$FindBin::Bin/../../test-bootstrap/t/lib";

use CodingAdventures::HistoricalWeb qw(
  encode_http09_request parse_http09_request decode_http09_response parse_html_tags_1992
);
use CodingAdventures::TestBootstrap::StrictJson ();
use CodingAdventures::TestBootstrap::Gens ();
use CodingAdventures::TestBootstrap::Runner ();
use CodingAdventures::TestBootstrap::Fuzz ();
use TBHelper qw(repo_root read_file);

my $root = repo_root();
my $coverage_mode = $ENV{HWEB_COVERAGE} ? 1 : 0;
my $fixture_path = "$root/code/specs/fixtures/historical-web-v1/vectors.json";
my $json_bytes = read_file($fixture_path);
my ($fixture, $json_error) = CodingAdventures::TestBootstrap::StrictJson::parse($json_bytes);
ok(defined $fixture && !defined $json_error, 'shared historical-web fixture parses strictly')
  or BAIL_OUT("invalid shared fixture: " . (defined $json_error ? $json_error : 'no value'));
is($fixture->{kind}, 'object', 'fixture root is an object');
my $fixture_obj = $fixture->{map};
for my $category (qw(http-0.9 html-tags-1992 exchanges)) {
  ok(exists $fixture_obj->{$category}, "fixture contains required $category category");
}

sub jv { return $_[0]{value} }
sub items { return @{ $_[0]{items} } }
sub hex_bytes {
  my ($hex) = @_;
  die "fixture hex is not even-length lower/upper hex" if !defined($hex) || length($hex) % 2 || $hex !~ /\A[0-9A-Fa-f]*\z/;
  return pack 'H*', $hex;
}
sub capture_error {
  my ($code) = @_;
  my ($value, $error);
  { local $@; my $ok = eval { $value = $code->(); 1 }; $error = $@ if !$ok }
  return ($value, $error);
}
sub error_kind {
  my ($error, $kind, $label) = @_;
  ok(blessed($error) && blessed($error) eq 'CodingAdventures::HistoricalWeb::Error', "$label throws typed profile error")
    or return;
  is($error->kind, $kind, "$label error kind");
}

sub actual_tree {
  my ($doc) = @_;
  my $nodes = $doc->nodes;
  my $attrs = $doc->attributes;
  my $walk;
  $walk = sub {
    my ($id) = @_;
    die "node index outside arena" if !defined($nodes->[$id]);
    my $node = $nodes->[$id];
    return $node->{text} if $node->{kind} eq 'text';
    my %attributes;
    for my $i ($node->{first_attribute_index} .. $node->{first_attribute_index} + $node->{attribute_count} - 1) {
      my $attr = $attrs->[$i] or die "attribute index outside arena";
      $attributes{$attr->{name}} = $attr->{value};
    }
    my @children;
    my $child = $node->{first_child_index};
    while ($child != -1) {
      push @children, $walk->($child);
      $child = $nodes->[$child]{next_sibling_index};
    }
    return { tag => $node->{tag}, attributes => \%attributes, children => \@children };
  };
  my @roots;
  my $root_id = $doc->first_root;
  while ($root_id != -1) {
    push @roots, $walk->($root_id);
    $root_id = $nodes->[$root_id]{next_sibling_index};
  }
  return \@roots;
}
sub expected_json_tree {
  my ($array) = @_;
  my @out;
  for my $item (@{$array->{items}}) {
    if ($item->{kind} eq 'string') { push @out, $item->{value}; next }
    die "fixture tree item must be object or string" if $item->{kind} ne 'object';
    my $m = $item->{map};
    my %attrs;
    my $am = $m->{attributes}{map};
    for my $name (@{$m->{attributes}{keys}}) {
      $attrs{$name} = $am->{$name}{kind} eq 'null' ? undef : $am->{$name}{value};
    }
    push @out, { tag => $m->{tag}{value}, attributes => \%attrs, children => expected_json_tree($m->{children}) };
  }
  return \@out;
}
sub fixture_array { return @{ $_[0]{items} } }

my $http = $fixture_obj->{'http-0.9'}{map};
my %http_counts;
for my $vector (@{$http->{requests}{items}}) {
  my $m = $vector->{map};
  my $address = $m->{address}{value};
  my $wire = hex_bytes($m->{wire_hex}{value});
  is(encode_http09_request($address), "GET $address\r\n", "encoder emits canonical CRLF for $address");
  is(parse_http09_request($wire), $address, "request parser accepts fixture request $address");
  $http_counts{requests}++;
}
for my $value (@{$http->{invalid_addresses}{items}}) {
  my ($unused, $error) = capture_error(sub { encode_http09_request($value->{value}) });
  error_kind($error, 'invalid_address', 'fixture invalid address');
  $http_counts{invalid_addresses}++;
}
for my $value (@{$http->{invalid_request_hex}{items}}) {
  my ($unused, $error) = capture_error(sub { parse_http09_request(hex_bytes($value->{value})) });
  error_kind($error, 'invalid_request', 'fixture invalid request');
  $http_counts{invalid_requests}++;
}
for my $prefix ('', 'G', 'GE', 'GET') {
  my ($unused, $error) = capture_error(sub { parse_http09_request($prefix) });
  error_kind($error, 'invalid_request', "truncated request prefix " . unpack('H*', $prefix));
  is($error->offset, length($prefix), 'truncated request points at first absent byte');
}
is(parse_http09_request("GET /x\r\n"), '/x', 'explicit CRLF removes one framing CR');
for my $vector (@{$http->{responses}{items}}) {
  my $m = $vector->{map};
  is(decode_http09_response(hex_bytes($m->{wire_hex}{value})), $m->{body}{value}, 'response fixture preserves exact ASCII bytes');
  $http_counts{responses}++;
}
for my $value (@{$http->{invalid_response_hex}{items}}) {
  my ($unused, $error) = capture_error(sub { decode_http09_response(hex_bytes($value->{value})) });
  error_kind($error, 'invalid_response', 'fixture invalid response');
  $http_counts{invalid_responses}++;
}
ok($http_counts{requests} && $http_counts{invalid_addresses} && $http_counts{invalid_requests}
  && $http_counts{responses} && $http_counts{invalid_responses}, 'all HTTP fixture categories were nonempty and replayed');

my $html_vectors = $fixture_obj->{'html-tags-1992'};
my %html_ids;
for my $vector (@{$html_vectors->{items}}) {
  my $m = $vector->{map};
  my $id = $m->{id}{value};
  $html_ids{$id}++;
  my $doc = parse_html_tags_1992($m->{source}{value});
  is_deeply(actual_tree($doc), expected_json_tree($m->{tree}), "shared HTML vector $id exact indexed tree");
}
ok(keys(%html_ids) >= 10, 'HTML fixture corpus has the expected breadth');

for my $exchange (@{$fixture_obj->{exchanges}{items}}) {
  my $m = $exchange->{map};
  my $address = $m->{address}{value};
  is(encode_http09_request($address), hex_bytes($m->{request_hex}{value}), 'exchange request wire exact');
  is(parse_http09_request(hex_bytes($m->{request_hex}{value})), $address, 'exchange request round trip');
  is_deeply(actual_tree(parse_html_tags_1992(decode_http09_response(hex_bytes($m->{response_hex}{value})))),
    expected_json_tree($m->{tree}), 'exchange response parses to exact indexed tree');
}
ok(@{$fixture_obj->{exchanges}{items}}, 'exchange fixture category is nonempty');

# The request parser's independent oracle is over complete framing.  A payload CR is
# consumed only when the complete wire ends in CRLF; this is why the LF case can accept it.
sub oracle_request {
  my ($wire) = @_;
  my $line;
  if (length($wire) >= 2 && substr($wire, -2) eq "\r\n") { $line = substr($wire, 0, -2) }
  elsif (length($wire) >= 1 && substr($wire, -1) eq "\n") { $line = substr($wire, 0, -1) }
  else { return (0, undef) }
  return (0, undef) if substr($line, 0, 4) ne "GET ";
  my $address = substr($line, 4);
  return (0, undef) if !length($address) || $address =~ /[^\x21-\x7e]/;
  return (1, $address);
}
my $wire_cases = 0;
my ($wire_accepted, $wire_rejected) = (0, 0);
my @wire_mismatches;
for my $len (0 .. 2) {
  my $limit = 256 ** $len;
  for my $word (0 .. $limit - 1) {
    my $payload = '';
    my $n = $word;
    for (1 .. $len) { $payload .= chr($n & 255); $n = int($n / 256) }
    for my $ending ("\n", "\r\n") {
      my $wire = "GET $payload$ending";
      my ($accepted, $expected) = oracle_request($wire);
      my ($actual, $error) = capture_error(sub { parse_http09_request($wire) });
      if ($accepted) {
        $wire_accepted++;
        push @wire_mismatches, sprintf('accepted input mismatch payload-length=%d word=%d ending=%s', $len, $word, unpack('H*', $ending))
          if defined($error) || !defined($actual) || $actual ne $expected;
      } else {
        $wire_rejected++;
        push @wire_mismatches, sprintf('rejected input mismatch payload-length=%d word=%d ending=%s', $len, $word, unpack('H*', $ending))
          if defined($actual) || !blessed($error) || !$error->isa('CodingAdventures::HistoricalWeb::Error') || $error->kind ne 'invalid_request';
      }
      $wire_cases++;
    }
  }
}
is($wire_cases, 131586, 'all payload octets of lengths zero through two under both endings checked');
is($wire_accepted + $wire_rejected, 131586, 'oracle classified every exhaustive request');
is($wire_accepted, 17954, 'full-wire oracle admits exactly 17,954 short frames including LF-final-CR framing');
is(scalar(@wire_mismatches), 0, 'production parser matches independent full-wire request oracle')
  or diag(join("\n", @wire_mismatches[0 .. ($#wire_mismatches < 9 ? $#wire_mismatches : 9)]));

for my $byte (0 .. 255) {
  my $body = chr $byte;
  my ($actual, $error) = capture_error(sub { decode_http09_response($body) });
  if ($byte <= 0x7f) { is($actual, $body, sprintf('response octet %02x preserved', $byte)) }
  else { ok(!defined($actual) && blessed($error) && $error->kind eq 'invalid_response', sprintf('response octet %02x rejected', $byte)) }
}

# Values are copied to octet strings before validation; no input scalar is modified.
my $latin1 = "\x{e9}";
utf8::upgrade($latin1);
my $latin1_before = $latin1;
my ($ignored_address, $latin1_error) = capture_error(sub { encode_http09_request($latin1) });
error_kind($latin1_error, 'invalid_address', 'losslessly downgraded flagged Latin-1 address');
is($latin1, $latin1_before, 'flagged HTTP input remains unchanged');
is($latin1_error->offset, 0, 'Latin-1 address reports first offending octet');
my ($ignored_ref, $ref_error) = capture_error(sub { encode_http09_request([]) });
error_kind($ref_error, 'invalid_address', 'reference is not coerced into address bytes');
my $wide = "a\x{100}";
utf8::upgrade($wide);
my ($ignored_wide, $wide_error) = capture_error(sub { parse_http09_request($wide) });
error_kind($wide_error, 'invalid_request', 'non-downgradable HTTP request');
ok(!defined($wide_error->offset), 'wide character has no corresponding octet offset');
my $invalid_http_storage = "\xc0\x80";
Encode::_utf8_on($invalid_http_storage);
my ($unused_http_storage, $http_storage_error) = capture_error(sub { parse_http09_request($invalid_http_storage) });
error_kind($http_storage_error, 'invalid_request', 'malformed flagged HTTP byte storage is rejected');
ok(!defined($http_storage_error->offset), 'malformed HTTP storage has no byte offset');
is($ref_error->message, "$ref_error", 'typed error exposes a stable readable message');
my $invalid_storage = "\xc0\x80";
Encode::_utf8_on($invalid_storage);
my ($unused_storage, $storage_error) = capture_error(sub { parse_html_tags_1992($invalid_storage) });
error_kind($storage_error, 'invalid_unicode', 'flagged malformed UTF-8 storage is rejected');
ok(!defined($storage_error->offset), 'invalid UTF-8 storage has no scalar index');
my ($unused_undef_source, $undef_source_error) = capture_error(sub { parse_html_tags_1992(undef) });
error_kind($undef_source_error, 'invalid_unicode', 'undefined HTML input is rejected');
my ($unused_ref_source, $ref_source_error) = capture_error(sub { parse_html_tags_1992([]) });
error_kind($ref_source_error, 'invalid_unicode', 'reference HTML input is rejected');

# Byte-string and character-string semantics are distinct by contract.
my $ascii_flagged = "<p>plain</p>";
utf8::upgrade($ascii_flagged);
is_deeply(actual_tree(parse_html_tags_1992($ascii_flagged)), [{ tag => 'p', attributes => {}, children => [] }, 'plain'], 'flagged ASCII HTML accepted');
my $raw_unicode = 'prefix<xmp>short ' . chr(0xe9) . '</XMP><p>after</p>';
utf8::upgrade($raw_unicode);
is_deeply(actual_tree(parse_html_tags_1992($raw_unicode)), [
  'prefix', { tag => 'xmp', attributes => {}, children => ['short ' . chr(0xe9)] },
  { tag => 'p', attributes => {}, children => [] }, 'after',
], 'raw-text delimiter search preserves UTF-8-flagged Unicode and following element');
for my $raw_case (
  ['xmp', 'XMP'],
  ['listing', 'LISTING'],
) {
  my ($tag, $end_spelling) = @$raw_case;
  my $source = 'head<' . $tag . '>v' . chr(0x6c34) . '</WRONG></' . $end_spelling . '><h1>tail</h1>';
  utf8::upgrade($source);
  my $tree = actual_tree(parse_html_tags_1992($source));
  is($tree->[0], 'head', "$tag raw mode retains preceding text");
  is($tree->[1]{children}[0], 'v' . chr(0x6c34) . '</WRONG>', "$tag raw mode preserves multibyte characters and false end candidates");
  is($tree->[-1]{tag}, 'h1', "$tag raw mode resumes at following tag when profile permits");
}
my $plaintext_source = 'head<plaintext>v' . chr(0x6c34) . '</WRONG></PLAINTEXT><h1>tail</h1>';
utf8::upgrade($plaintext_source);
my $plaintext_tree = actual_tree(parse_html_tags_1992($plaintext_source));
is($plaintext_tree->[1]{children}[0], 'v' . chr(0x6c34) . '</WRONG></PLAINTEXT><h1>tail</h1>',
  'plaintext mode preserves multibyte text and continues through EOF');
my $unicode_malformed = 'before <1' . chr(0x1f6f0) . 'after<a href="' . chr(0x6c34) . '">x</a>';
utf8::upgrade($unicode_malformed);
my $unicode_malformed_tree = actual_tree(parse_html_tags_1992($unicode_malformed));
is($unicode_malformed_tree->[0], 'before <1' . chr(0x1f6f0) . 'after', 'Unicode scalar adjacent to malformed markup is preserved');
is($unicode_malformed_tree->[1]{attributes}{href}, chr(0x6c34), 'quoted Unicode anchor value is preserved');
my $unquoted_unicode = '<a href=' . chr(0x6c34) . '>x</a>';
utf8::upgrade($unquoted_unicode);
is(actual_tree(parse_html_tags_1992($unquoted_unicode))->[0]{attributes}{href}, chr(0x6c34), 'unquoted Unicode anchor value is preserved');
my $space_after_equals = actual_tree(parse_html_tags_1992('<a href=   >x</a>'));
is($space_after_equals->[0]{attributes}{href}, undef, 'whitespace-only anchor value remains valueless');
my $malformed_anchor = actual_tree(parse_html_tags_1992('<a href=/ok HREF==bad name type=>x</a>'));
is($malformed_anchor->[0]{attributes}{href}, '/ok', 'malformed duplicate does not replace first recognized value');
is($malformed_anchor->[0]{attributes}{name}, undef, 'valueless anchor name is retained');
is($malformed_anchor->[0]{attributes}{type}, undef, 'empty unquoted anchor type is retained as valueless');
my $markup_boundaries = actual_tree(parse_html_tags_1992(
  '<ul><li>outer<menu><li>inner</menu>resume</ul><dl><dt>term<dl><dd>nested</dl>continued</dl>'
  . '<h1>one<h2>two</h3>three</h1>tail<h4>last</h4>'
));
ok(@$markup_boundaries >= 3, 'nested list, definition, and heading scopes build multiple roots');
if (!$coverage_mode) {
  my $all_scalars = pack('U*', 0 .. 0xd7ff) . pack('U*', 0xe000 .. 0x10ffff);
  is(length($all_scalars), 1_112_064, 'full scalar sweep contains exactly 1,112,064 values');
  my $all_scalar_tree = actual_tree(parse_html_tags_1992($all_scalars));
  is(scalar(@$all_scalar_tree), 1, 'all valid Unicode scalar values form one preserved text node');
  is($all_scalar_tree->[0], $all_scalars, 'full valid Unicode scalar range round-trips exactly');
}
my $scalar_edge = "<p>\x{10ffff}</p>";
utf8::upgrade($scalar_edge);
is_deeply(actual_tree(parse_html_tags_1992($scalar_edge)),
  [{ tag => 'p', attributes => {}, children => [] }, "\x{10ffff}"], 'highest Unicode scalar is accepted and preserved');
my $octet_text = "\xff";
ok(!utf8::is_utf8($octet_text), 'unflagged byte input starts as an octet string');
is_deeply(actual_tree(parse_html_tags_1992($octet_text)), ["\xff"], 'unflagged 0xff is a valid U+00FF character');
my $surrogate = chr(0xd800);
utf8::upgrade($surrogate);
my ($unused_surrogate, $surrogate_error) = capture_error(sub { parse_html_tags_1992($surrogate) });
error_kind($surrogate_error, 'invalid_unicode', 'surrogate scalar is rejected');
is($surrogate_error->offset, 0, 'surrogate error offset is a character index');
my @surrogate_errors;
for my $codepoint (0xd800 .. 0xdfff) {
  my $scalar = chr($codepoint);
  utf8::upgrade($scalar);
  my ($unused, $error) = capture_error(sub { parse_html_tags_1992($scalar) });
  push @surrogate_errors, sprintf('%04x', $codepoint)
    if !blessed($error) || $error->kind ne 'invalid_unicode' || !defined($error->offset) || $error->offset != 0;
}
is(scalar(@surrogate_errors), 0, 'all 2,048 isolated UTF-16 surrogate code points are rejected at character index zero')
  or diag(join(', ', @surrogate_errors[0 .. ($#surrogate_errors < 9 ? $#surrogate_errors : 9)]));
my $above_scalar = chr(0x110000);
utf8::upgrade($above_scalar);
my ($unused_above, $above_error) = capture_error(sub { parse_html_tags_1992($above_scalar) });
error_kind($above_error, 'invalid_unicode', 'code point above Unicode maximum is rejected');
is($above_error->offset, 0, 'out-of-range error offset is a character index');

my $doc = parse_html_tags_1992('<p><a href=/first HREF=/second name type="">x</a></p>');
my $nodes = $doc->nodes;
my $attrs = $doc->attributes;
my ($anchor) = grep { $_->{kind} eq 'element' && $_->{tag} eq 'a' } @$nodes;
ok(defined $anchor, 'anchor node found');
is($anchor->{attribute_count}, 3, 'recognized attributes are bounded and duplicates ignored');
is($attrs->[$anchor->{first_attribute_index}]{value}, '/first', 'first duplicate HREF wins');
is($attrs->[$anchor->{first_attribute_index} + 1]{value}, undef, 'valueless name remains undefined');
is($attrs->[$anchor->{first_attribute_index} + 2]{value}, '', 'empty quoted value remains distinct');
my $before_nodes = $doc->node_count;
is($doc->node_at(0)->{tag}, $nodes->[0]{tag}, 'in-range node lookup returns a detached record');
my $copy_nodes = $doc->nodes;
$copy_nodes->[0]{tag} = 'mutated';
isnt($doc->nodes->[0]{tag}, 'mutated', 'node snapshots do not mutate retained arena');
my $copy_attr = $doc->attribute_at($anchor->{first_attribute_index});
$copy_attr->{name} = 'mutated';
isnt($doc->attribute_at($anchor->{first_attribute_index})->{name}, 'mutated', 'attribute accessors return detached copies');
ok(!defined $doc->node_at(-1) && !defined $doc->node_at($before_nodes), 'node lookup returns undef outside arena');
ok(!defined $doc->attribute_at(-1) && !defined $doc->attribute_at($doc->attribute_count), 'attribute lookup returns undef outside arena');
my ($unused_invalid_doc, $invalid_doc_error) = capture_error(sub { CodingAdventures::HistoricalWeb::HtmlDocument::node_count({}) });
like("$invalid_doc_error", qr/invalid HistoricalWeb document handle/, 'detached document handles fail closed');

# The parser is iterative: deeply nested scopes stay as a flat arena and don't recurse
# while constructing, traversing, or discarding it.  Repeated unmatched end tags are misses.
my $depth = 12000;
my $deep_source = '<address>' x $depth . '</a></a>plain' . '</address>' x $depth;
my $deep = TBHelper::bounded_by(20, sub { parse_html_tags_1992($deep_source) });
is($deep->node_count, $depth + 1, 'deep nested document has one element per level plus text');
my $deep_nodes = $deep->nodes;
is($deep_nodes->[0]{tag}, 'address', 'deep root node has expected tag');
is($deep_nodes->[$depth]{kind}, 'text', 'text remains a leaf below unmatched closes');
is($deep_nodes->[$depth]{text}, 'plain', 'repeated unmatched closes are ignored');
undef $deep;

# Shared property engine: every byte sequence is classified by the independent oracle,
# and successful results are exact.  A typed profile rejection is expected, anything else dies.
my $property_cases = $coverage_mode ? 64 : 450;
my $valid_address_cases = $coverage_mode ? 64 : 450;
my $property = CodingAdventures::TestBootstrap::Runner::check(
  0x48454231,
  CodingAdventures::TestBootstrap::Gens::bytes(0, 24),
  sub {
    my ($payload) = @_;
    my $wire = "GET $payload\n";
    my ($accepted, $expected) = oracle_request($wire);
    my ($actual, $error) = capture_error(sub { parse_http09_request($wire) });
    return $accepted ? (defined($error) ? 0 : $actual eq $expected) :
      (!defined($actual) && blessed($error) && $error->kind eq 'invalid_request');
  },
  CodingAdventures::TestBootstrap::Runner::Options->new({ num_tests => $property_cases, ci => 'off' }),
);
ok($property->{passed} && $property->{cases_run} == $property_cases, "VER05 byte property executed and passed $property_cases cases")
  or diag($property->{message} // 'property failed');
my $valid_address_property = CodingAdventures::TestBootstrap::Runner::check(
  0x48454233,
  CodingAdventures::TestBootstrap::Gens::bytes(1, 24),
  sub {
    my ($bytes) = @_;
    my $address = join '', map { chr(0x21 + (ord($_) % 94)) } split //, $bytes;
    my $wire = encode_http09_request($address);
    return $wire eq "GET $address\r\n" && parse_http09_request($wire) eq $address ? 1 : 0;
  },
  CodingAdventures::TestBootstrap::Runner::Options->new({ num_tests => $valid_address_cases, ci => 'off' }),
);
ok($valid_address_property->{passed} && $valid_address_property->{cases_run} == $valid_address_cases,
  "VER05 generated valid printable-address round trips pass $valid_address_cases cases")
  or diag($valid_address_property->{message} // 'valid-address property failed');

my @fuzz_seeds = ("GET /\r\n", "GET /a\n", "GET \n", "GET / \n", "GET /\xff\r\n", '<p>x</p>', "<a href=/x>y</a>");
sub arena_valid {
  my ($doc) = @_;
  my $nodes = $doc->nodes;
  my $attrs = $doc->attributes;
  return 0 if $doc->node_count != @$nodes || $doc->attribute_count != @$attrs;
  my %roots;
  for my $i (0 .. $#$nodes) {
    my $n = $nodes->[$i];
    return 0 if $n->{kind} ne 'text' && $n->{kind} ne 'element';
    if ($n->{parent_index} == -1) { $roots{$i} = 1 }
    elsif ($n->{parent_index} < 0 || $n->{parent_index} >= $i) { return 0 }
    for my $link (qw(first_child_index next_sibling_index)) {
      my $target = $n->{$link};
      return 0 if $target != -1 && ($target <= $i || $target >= @$nodes);
    }
    return 0 if $n->{attribute_count} < 0;
    if ($n->{attribute_count}) {
      return 0 if $n->{first_attribute_index} < 0 ||
        $n->{first_attribute_index} + $n->{attribute_count} > @$attrs;
    } elsif ($n->{first_attribute_index} != -1) { return 0 }
  }
  return 0 if scalar(keys %roots) != $doc->root_count;
  return 0 if ($doc->root_count ? $doc->first_root != 0 : $doc->first_root != -1);
  return 1;
}
my $fuzz = CodingAdventures::TestBootstrap::Fuzz::run(
  \@fuzz_seeds,
  CodingAdventures::TestBootstrap::Fuzz::Options->new({ max_iterations => $coverage_mode ? 100 : 2500, seed => 0x48454232,
    max_input_len => 96, base_energy => 8, timeout_ms => 2000, ci => 'off' }),
  sub {
    my ($bytes, $handle) = @_;
    $handle->edge($handle->edge_id('http/valid-prefix')) if substr($bytes, 0, 4) eq 'GET ';
    $handle->edge($handle->edge_id('html/open-markup')) if index($bytes, '<') >= 0;
    $handle->edge($handle->edge_id('html/attribute')) if $bytes =~ /\b(?:href|name|type)/i;
    my ($parsed, $err) = capture_error(sub { parse_http09_request($bytes) });
    my ($expected_ok, $expected) = oracle_request($bytes);
    die 'HTTP oracle mismatch' if $expected_ok ? (defined($err) || $parsed ne $expected) :
      (defined($parsed) || !blessed($err) || $err->kind ne 'invalid_request');
    $handle->edge($handle->edge_id('http/accepted')) if $expected_ok;
    $handle->edge($handle->edge_id('http/rejected')) if !$expected_ok;
    my $doc = parse_html_tags_1992($bytes); # unflagged Perl strings are valid 0..255 code points
    die 'HTML parser rejected valid character input' if !arena_valid($doc);
    $handle->edge($handle->edge_id('html/element')) if $doc->node_count && grep { $_->{kind} eq 'element' } @{$doc->nodes};
    $handle->edge($handle->edge_id('html/text')) if grep { $_->{kind} eq 'text' } @{$doc->nodes};
    $handle->edge($handle->edge_id('html/attribute')) if $doc->attribute_count;
    return;
  },
);
my $fuzz_cases = $coverage_mode ? 100 : 2500;
ok(CodingAdventures::TestBootstrap::Fuzz::Report::clean($fuzz) && $fuzz->{iterations} == $fuzz_cases,
  'VER06 semantic fuzz campaign completed cleanly');
ok($fuzz->{total_edges} > 1, 'VER06 campaign reports semantic coverage edges');
diag("VER05 cases=$property->{cases_run} + $valid_address_property->{cases_run}; surrogate rejects=2048; exhaustive wire pairs=$wire_cases; VER06 iterations=$fuzz->{iterations}, edges=$fuzz->{total_edges}");

done_testing();
