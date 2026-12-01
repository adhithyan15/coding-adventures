package CodingAdventures::HistoricalWeb;

use strict;
use warnings;
use parent 'Exporter';
use Hash::Util::FieldHash qw(fieldhash);

our $VERSION = '0.01';
our @EXPORT_OK = qw(
    encode_http09_request
    parse_http09_request
    decode_http09_response
    parse_html_tags_1992
);

# The document state is held in a fieldhash keyed by an opaque blessed scalar
# reference. The public object itself contains no mutable arena to leak.
fieldhash my %DOCUMENT_STATE;
my $DOCUMENT_STATE_FOR = sub { return $DOCUMENT_STATE{$_[0]}; };
my $NEW_DOCUMENT;

my $NO_INDEX = -1;
my @TAG_NAMES = qw(
    unknown title address a h1 h2 h3 h4 h5 h6 ul menu dir li dl dt dd
    p isindex xmp listing plaintext
);
my %TAG_ID = map { $TAG_NAMES[$_] => $_ } 0 .. $#TAG_NAMES;
my %ENTITY = (
    '&lt;'   => '<',
    '&gt;'   => '>',
    '&amp;'  => '&',
);
my @ENTITY_NAMES = ('&lt;', '&gt;', '&amp;');

# Convert an input scalar into a private, one-byte snapshot. Perl's UTF-8 flag
# is metadata about representation, not proof that a string is wire octets.
sub _octet_snapshot {
    my ($value, $kind) = @_;
    if (!defined($value) || ref($value)) {
        die CodingAdventures::HistoricalWeb::Error->new(
            $kind, undef, 'expected a scalar byte string'
        );
    }
    my $copy = $value;
    if (!utf8::valid($copy)) {
        die CodingAdventures::HistoricalWeb::Error->new(
            $kind, undef, 'input has invalid Perl UTF-8 storage'
        );
    }
    if (!utf8::downgrade($copy, 1)) {
        die CodingAdventures::HistoricalWeb::Error->new(
            $kind, undef, 'input contains a character that cannot be represented as one byte'
        );
    }
    return $copy;
}

sub encode_http09_request {
    my ($address) = @_;
    my $bytes = _octet_snapshot($address, 'invalid_address');
    my $length = length($bytes);
    if ($length == 0) {
        die CodingAdventures::HistoricalWeb::Error->new(
            'invalid_address', undef, 'HTTP/0.9 address must not be empty'
        );
    }
    for (my $index = 0; $index < $length; $index++) {
        my $octet = ord(substr($bytes, $index, 1));
        if ($octet < 0x21 || $octet > 0x7e) {
            die CodingAdventures::HistoricalWeb::Error->new(
                'invalid_address', $index, 'HTTP/0.9 address must be printable ASCII'
            );
        }
    }
    return 'GET ' . $bytes . "\r\n";
}

sub parse_http09_request {
    my ($request) = @_;
    my $wire = _octet_snapshot($request, 'invalid_request');
    my $prefix = 'GET ';
    my $prefix_length = length($prefix);
    my $wire_length = length($wire);
    my $compared = $wire_length < $prefix_length ? $wire_length : $prefix_length;
    for (my $index = 0; $index < $compared; $index++) {
        if (substr($wire, $index, 1) ne substr($prefix, $index, 1)) {
            die CodingAdventures::HistoricalWeb::Error->new(
                'invalid_request', $index, 'malformed HTTP/0.9 request'
            );
        }
    }
    if ($wire_length < $prefix_length) {
        die CodingAdventures::HistoricalWeb::Error->new(
            'invalid_request', $wire_length, 'malformed HTTP/0.9 request'
        );
    }
    if ($wire_length == 0 || substr($wire, -1, 1) ne "\n") {
        die CodingAdventures::HistoricalWeb::Error->new(
            'invalid_request', $wire_length, 'malformed HTTP/0.9 request'
        );
    }
    my $address_end = $wire_length - 1;
    if ($address_end > 0 && substr($wire, $address_end - 1, 1) eq "\r") {
        $address_end--;
    }
    if ($address_end <= $prefix_length) {
        die CodingAdventures::HistoricalWeb::Error->new(
            'invalid_request', $prefix_length, 'malformed HTTP/0.9 request'
        );
    }
    my $address = substr($wire, $prefix_length, $address_end - $prefix_length);
    for (my $index = 0; $index < length($address); $index++) {
        my $octet = ord(substr($address, $index, 1));
        if ($octet < 0x21 || $octet > 0x7e) {
            die CodingAdventures::HistoricalWeb::Error->new(
                'invalid_request', $prefix_length + $index,
                'malformed HTTP/0.9 request'
            );
        }
    }
    return $address;
}

sub decode_http09_response {
    my ($body) = @_;
    my $bytes = _octet_snapshot($body, 'invalid_response');
    for (my $index = 0; $index < length($bytes); $index++) {
        my $octet = ord(substr($bytes, $index, 1));
        if ($octet > 0x7f) {
            die CodingAdventures::HistoricalWeb::Error->new(
                'invalid_response', $index, 'HTTP/0.9 response body must be ASCII'
            );
        }
    }
    return $bytes;
}

sub _error {
    my ($kind, $offset, $message) = @_;
    return CodingAdventures::HistoricalWeb::Error->new($kind, $offset, $message);
}

sub _validate_unicode {
    my ($source) = @_;
    if (!utf8::valid($source)) {
        die _error('invalid_unicode', undef, 'HTML input has invalid Perl UTF-8 storage');
    }
    my $character_index = 0;
    my $scan = $source;
    pos($scan) = 0;
    while ($scan =~ /([\s\S])/g) {
        my $codepoint = ord($1);
        if (($codepoint >= 0xd800 && $codepoint <= 0xdfff) || $codepoint > 0x10ffff) {
            die _error('invalid_unicode', $character_index, 'HTML input contains a non-scalar value');
        }
        $character_index++;
    }
}

sub _ascii_alpha {
    my ($character) = @_;
    my $code = ord($character);
    return ($code >= 0x41 && $code <= 0x5a) || ($code >= 0x61 && $code <= 0x7a);
}

sub _name_character {
    my ($character) = @_;
    my $code = ord($character);
    return _ascii_alpha($character)
        || ($code >= 0x30 && $code <= 0x39)
        || $code == 0x2d;
}

sub _tag_space {
    my ($character) = @_;
    return $character eq ' ' || $character eq "\t" || $character eq "\n"
        || $character eq "\r" || $character eq "\f";
}

sub _ascii_lower {
    my ($text) = @_;
    $text =~ tr/A-Z/a-z/;
    return $text;
}

sub _ascii_equal_at {
    my ($source, $start, $needle) = @_;
    my $needle_length = length($needle);
    return 0 if $start < 0 || $needle_length > length($source) - $start;
    for (my $index = 0; $index < $needle_length; $index++) {
        my $left = ord(substr($source, $start + $index, 1));
        my $right = ord(substr($needle, $index, 1));
        $left += 0x20 if $left >= 0x41 && $left <= 0x5a;
        return 0 if $left != $right;
    }
    return 1;
}

sub _identify_tag {
    my ($source, $start, $length) = @_;
    for my $index (1 .. $#TAG_NAMES) {
        my $name = $TAG_NAMES[$index];
        next if length($name) != $length;
        return $index if _ascii_equal_at($source, $start, $name);
    }
    return 0;
}

sub _parse_tag_at {
    my ($source, $start) = @_;
    my $source_length = length($source);
    my $cursor = $start + 1;
    my $closing = $cursor < $source_length && substr($source, $cursor, 1) eq '/';
    $cursor++ if $closing;
    return undef if $cursor >= $source_length || !_ascii_alpha(substr($source, $cursor, 1));
    my $name_start = $cursor++;
    while ($cursor < $source_length && _name_character(substr($source, $cursor, 1))) {
        $cursor++;
    }
    my $tag_id = _identify_tag($source, $name_start, $cursor - $name_start);
    return undef if $cursor >= $source_length || substr($source, $cursor, 1) eq '<';
    if (substr($source, $cursor, 1) eq '>') {
        return {
            tag_id => $tag_id,
            closing => $closing ? 1 : 0,
            attributes_start => $cursor,
            attributes_end => $cursor,
            end => $cursor + 1,
        };
    }
    return undef if !_tag_space(substr($source, $cursor, 1));
    my $attributes_start = $cursor;
    while ($cursor < $source_length) {
        my $character = substr($source, $cursor, 1);
        if ($character eq '>') {
            return {
                tag_id => $tag_id,
                closing => $closing ? 1 : 0,
                attributes_start => $attributes_start,
                attributes_end => $cursor,
                end => $cursor + 1,
            };
        }
        return undef if $character eq '<';
        if ($character eq '"' || $character eq "'") {
            my $quote = $character;
            $cursor++;
            while ($cursor < $source_length
                && substr($source, $cursor, 1) ne $quote
                && substr($source, $cursor, 1) ne '<')
            {
                $cursor++;
            }
            return undef if $cursor >= $source_length || substr($source, $cursor, 1) ne $quote;
        }
        $cursor++;
    }
    return undef;
}

sub _append_decoded {
    my ($destination, $source, $start, $finish) = @_;
    my $cursor = $start;
    while ($cursor < $finish) {
        my $matched = 0;
        if (substr($source, $cursor, 1) eq '&') {
            for my $entity (@ENTITY_NAMES) {
                my $entity_length = length($entity);
                if ($entity_length <= $finish - $cursor
                    && substr($source, $cursor, $entity_length) eq $entity)
                {
                    $$destination .= $ENTITY{$entity};
                    $cursor += $entity_length;
                    $matched = 1;
                    last;
                }
            }
        }
        if (!$matched) {
            $$destination .= substr($source, $cursor, 1);
            $cursor++;
        }
    }
}

sub _parse_attribute_at {
    my ($source, $limit, $position) = @_;
    my $cursor = $position;
    while ($cursor < $limit && _tag_space(substr($source, $cursor, 1))) {
        $cursor++;
    }
    return undef if $cursor == $position || $cursor >= $limit
        || !_ascii_alpha(substr($source, $cursor, 1));
    my $name_start = $cursor++;
    while ($cursor < $limit && _name_character(substr($source, $cursor, 1))) {
        $cursor++;
    }
    my $name = substr($source, $name_start, $cursor - $name_start);
    my $value_start = $cursor;
    while ($cursor < $limit && _tag_space(substr($source, $cursor, 1))) {
        $cursor++;
    }
    return { name => $name, value => undef, next => $value_start }
        if $cursor >= $limit || substr($source, $cursor, 1) ne '=';
    $cursor++;
    while ($cursor < $limit && _tag_space(substr($source, $cursor, 1))) {
        $cursor++;
    }
    return { name => $name, value => undef, next => $value_start } if $cursor >= $limit;
    my $character = substr($source, $cursor, 1);
    if ($character eq '"' || $character eq "'") {
        my $quote = $character;
        my $quoted_start = ++$cursor;
        while ($cursor < $limit && substr($source, $cursor, 1) ne $quote) {
            $cursor++;
        }
        return undef if $cursor >= $limit;
        return {
            name => $name,
            value => substr($source, $quoted_start, $cursor - $quoted_start),
            next => $cursor + 1,
        };
    }
    my $unquoted_start = $cursor;
    while ($cursor < $limit) {
        my $current = substr($source, $cursor, 1);
        last if _tag_space($current) || $current =~ /["'=<>]/;
        $cursor++;
    }
    return { name => $name, value => undef, next => $value_start }
        if $cursor == $unquoted_start;
    return {
        name => $name,
        value => substr($source, $unquoted_start, $cursor - $unquoted_start),
        next => $cursor,
    };
}

sub _decode_attribute {
    my ($value) = @_;
    my $decoded = '';
    _append_decoded(\$decoded, $value, 0, length($value));
    die 'internal error: attribute decoder split a UTF-8 sequence'
        if !utf8::decode($decoded);
    return $decoded;
}

sub _anchor_attributes {
    my ($source, $start, $limit) = @_;
    my @attributes;
    my %seen;
    my $cursor = $start;
    while ($cursor < $limit) {
        my $parsed = _parse_attribute_at($source, $limit, $cursor);
        last if !defined $parsed;
        my $name = _ascii_lower($parsed->{name});
        if (($name eq 'href' || $name eq 'name' || $name eq 'type') && !$seen{$name}) {
            $seen{$name} = 1;
            push @attributes, {
                name => $name,
                value => defined($parsed->{value}) ? _decode_attribute($parsed->{value}) : undef,
            };
        }
        last if $parsed->{next} <= $cursor;
        $cursor = $parsed->{next};
    }
    return \@attributes;
}

sub _find_raw_end {
    my ($source, $cursor, $tag_id) = @_;
    my $needle = '</' . $TAG_NAMES[$tag_id] . '>';
    my $source_length = length($source);
    while (1) {
        my $start = index($source, '</', $cursor);
        return undef if $start < 0;
        if (length($needle) <= $source_length - $start
            && _ascii_equal_at($source, $start, $needle))
        {
            return [$start, $start + length($needle)];
        }
        $cursor = $start + 2;
    }
}

sub _append_node {
    my ($state, $node, $tag_id) = @_;
    my $index = scalar @{$state->{nodes}};
    my $parent = $node->{parent_index};
    push @{$state->{nodes}}, $node;
    push @{$state->{metadata}}, {
        previous_open => $state->{latest_open}[$tag_id],
        stack_slot => scalar @{$state->{open_stack}},
        tag_id => $tag_id,
        last_child => $NO_INDEX,
    };
    if ($parent != $NO_INDEX) {
        my $parent_node = $state->{nodes}[$parent];
        if ($parent_node->{first_child_index} == $NO_INDEX) {
            $parent_node->{first_child_index} = $index;
        } else {
            my $previous = $state->{metadata}[$parent]{last_child};
            $state->{nodes}[$previous]{next_sibling_index} = $index;
        }
        $state->{metadata}[$parent]{last_child} = $index;
    } else {
        if ($state->{last_root} != $NO_INDEX) {
            $state->{nodes}[$state->{last_root}]{next_sibling_index} = $index;
        }
        $state->{last_root} = $index;
        $state->{root_count}++;
    }
    $state->{latest_open}[$tag_id] = $index
        if $tag_id != 0 && !_is_empty_tag($tag_id);
    return $index;
}

sub _matching_slot {
    my ($state, $tag_id, @boundaries) = @_;
    my $candidate = $state->{latest_open}[$tag_id];
    return $NO_INDEX if $candidate == $NO_INDEX;
    my $newest_boundary = $NO_INDEX;
    for my $boundary (@boundaries) {
        my $boundary_node = $state->{latest_open}[$boundary];
        if ($boundary_node != $NO_INDEX
            && ($newest_boundary == $NO_INDEX
                || $state->{metadata}[$boundary_node]{stack_slot}
                    > $state->{metadata}[$newest_boundary]{stack_slot}))
        {
            $newest_boundary = $boundary_node;
        }
    }
    if ($newest_boundary != $NO_INDEX
        && $state->{metadata}[$candidate]{stack_slot}
            <= $state->{metadata}[$newest_boundary]{stack_slot})
    {
        return $NO_INDEX;
    }
    return $state->{metadata}[$candidate]{stack_slot};
}

sub _close_to {
    my ($state, $slot) = @_;
    while (scalar(@{$state->{open_stack}}) > $slot) {
        my $index = pop @{$state->{open_stack}};
        my $tag_id = $state->{metadata}[$index]{tag_id};
        $state->{latest_open}[$tag_id] = $state->{metadata}[$index]{previous_open};
    }
}

sub _is_empty_tag {
    my ($tag_id) = @_;
    return $tag_id == $TAG_ID{p} || $tag_id == $TAG_ID{isindex};
}

sub _is_heading {
    my ($tag_id) = @_;
    return $tag_id >= $TAG_ID{h1} && $tag_id <= $TAG_ID{h6};
}

sub _flush_text {
    my ($state) = @_;
    return if length($state->{pending_text}) == 0;
    my $parent = @{$state->{open_stack}}
        ? $state->{open_stack}[-1]
        : $NO_INDEX;
    my $text = $state->{pending_text};
    die 'internal error: text decoder split a UTF-8 sequence'
        if !utf8::decode($text);
    my $node = {
        kind => 'text',
        parent_index => $parent,
        first_child_index => $NO_INDEX,
        next_sibling_index => $NO_INDEX,
        tag => '',
        text => $text,
        first_attribute_index => $NO_INDEX,
        attribute_count => 0,
    };
    _append_node($state, $node, 0);
    $state->{pending_text} = '';
}

sub _flush_text_range {
    my ($state, $source, $start, $finish, $decode) = @_;
    return if $start >= $finish;
    if ($decode) {
        _append_decoded(\$state->{pending_text}, $source, $start, $finish);
    } else {
        # Perl substr uses a character count here; `finish` is an exclusive
        # source coordinate, just like the scanner's other absolute indexes.
        $state->{pending_text} .= substr($source, $start, $finish - $start);
    }
}

sub _handle_tag {
    my ($state, $source, $tag, $closing) = @_;
    my $tag_id = $tag->{tag_id};
    my $close_slot = $NO_INDEX;
    if ($closing) {
        $close_slot = _matching_slot($state, $tag_id);
    } elsif ($tag_id == $TAG_ID{li}) {
        $close_slot = _matching_slot(
            $state, $tag_id, @TAG_ID{qw(ul menu dir)}
        );
    } elsif ($tag_id == $TAG_ID{dt} || $tag_id == $TAG_ID{dd}) {
        my $term = _matching_slot($state, $TAG_ID{dt}, $TAG_ID{dl});
        my $definition = _matching_slot($state, $TAG_ID{dd}, $TAG_ID{dl});
        $close_slot = $term == $NO_INDEX ? $definition
            : $definition == $NO_INDEX ? $term
            : $term > $definition ? $term : $definition;
    } elsif (_is_heading($tag_id)) {
        for my $heading ($TAG_ID{h1} .. $TAG_ID{h6}) {
            my $candidate = _matching_slot($state, $heading);
            $close_slot = $candidate
                if $candidate != $NO_INDEX
                    && ($close_slot == $NO_INDEX || $candidate > $close_slot);
        }
    }
    return if $closing && $close_slot == $NO_INDEX;

    _flush_text($state);
    _close_to($state, $close_slot) if $close_slot != $NO_INDEX;
    return if $closing;

    my $parent = @{$state->{open_stack}}
        ? $state->{open_stack}[-1]
        : $NO_INDEX;
    my $attributes = $tag_id == $TAG_ID{a}
        ? _anchor_attributes($source, $tag->{attributes_start}, $tag->{attributes_end})
        : [];
    my $first_attribute = @$attributes ? scalar @{$state->{attributes}} : $NO_INDEX;
    push @{$state->{attributes}}, @$attributes;
    my $node = {
        kind => 'element',
        parent_index => $parent,
        first_child_index => $NO_INDEX,
        next_sibling_index => $NO_INDEX,
        tag => $TAG_NAMES[$tag_id],
        text => '',
        first_attribute_index => $first_attribute,
        attribute_count => scalar @$attributes,
    };
    my $index = _append_node($state, $node, _is_empty_tag($tag_id) ? 0 : $tag_id);
    push @{$state->{open_stack}}, $index if !_is_empty_tag($tag_id);
}

sub parse_html_tags_1992 {
    my ($input) = @_;
    if (!defined($input) || ref($input)) {
        die _error('invalid_unicode', undef, 'expected an HTML character string');
    }
    my $source = $input;
    _validate_unicode($source);
    $source =~ s/\r\n/\n/g;
    # The scanner only recognizes ASCII syntax. Encoding the validated source
    # once makes every subsequent index/substr operation a monotonic byte scan;
    # completed text and attribute values are decoded back to Perl characters.
    utf8::upgrade($source);
    utf8::encode($source);
    my @latest_open = (($NO_INDEX) x scalar @TAG_NAMES);
    my $state = {
        nodes => [],
        attributes => [],
        metadata => [],
        open_stack => [],
        latest_open => \@latest_open,
        pending_text => '',
        root_count => 0,
        last_root => $NO_INDEX,
    };
    my $cursor = 0;
    my $source_length = length($source);
    my $raw_tag = 0;
    while ($cursor < $source_length) {
        if ($raw_tag != 0) {
            if ($raw_tag == $TAG_ID{plaintext}) {
                _flush_text_range($state, $source, $cursor, $source_length, 0);
                last;
            }
            my $raw_end = _find_raw_end($source, $cursor, $raw_tag);
            if (!defined $raw_end) {
                _flush_text_range($state, $source, $cursor, $source_length, 0);
                last;
            }
            _flush_text_range($state, $source, $cursor, $raw_end->[0], 0);
            $cursor = $raw_end->[1];
            my $ended_tag = $raw_tag;
            $raw_tag = 0;
            _handle_tag($state, $source, { tag_id => $ended_tag }, 1);
            next;
        }
        my $start = index($source, '<', $cursor);
        if ($start < 0) {
            _flush_text_range($state, $source, $cursor, $source_length, 1);
            last;
        }
        _flush_text_range($state, $source, $cursor, $start, 1) if $start > $cursor;
        if (substr($source, $start, 4) eq '<!--') {
            my $end = index($source, '-->', $start + 4);
            last if $end < 0;
            $cursor = $end + 3;
            next;
        }
        my $parsed = _parse_tag_at($source, $start);
        if (!defined $parsed) {
            _flush_text_range($state, $source, $start, $start + 1, 1);
            $cursor = $start + 1;
            next;
        }
        $cursor = $parsed->{end};
        my $tag_id = $parsed->{tag_id};
        next if $tag_id == 0 || ($parsed->{closing} && _is_empty_tag($tag_id));
        _handle_tag($state, $source, $parsed, $parsed->{closing});
        if (!$parsed->{closing} && $tag_id == $TAG_ID{plaintext}) {
            $raw_tag = $TAG_ID{plaintext};
        } elsif (!$parsed->{closing}
            && ($tag_id == $TAG_ID{xmp} || $tag_id == $TAG_ID{listing}))
        {
            $raw_tag = $tag_id;
        }
    }
    _flush_text($state);
    return $NEW_DOCUMENT->($state);
}

($NEW_DOCUMENT) = sub {
    my ($state) = @_;
    my $token;
    my $document = bless \$token, 'CodingAdventures::HistoricalWeb::HtmlDocument';
    $DOCUMENT_STATE{$document} = {
        nodes => $state->{nodes},
        attributes => $state->{attributes},
        root_count => $state->{root_count},
    };
    return $document;
};

package CodingAdventures::HistoricalWeb::Error;

use strict;
use warnings;
use overload '""' => sub { $_[0]->{message} }, fallback => 1;

sub new {
    my ($class, $kind, $offset, $message) = @_;
    return bless { kind => $kind, offset => $offset, message => $message }, $class;
}

sub kind { return $_[0]->{kind}; }
sub offset { return $_[0]->{offset}; }
sub message { return $_[0]->{message}; }

package CodingAdventures::HistoricalWeb::HtmlDocument;

use strict;
use warnings;

sub _copy_record {
    my ($record) = @_;
    return { %{$record} };
}

sub _valid_index {
    my ($index, $count) = @_;
    return 0 if !defined($index) || ref($index) || $index !~ /\A(?:0|[1-9][0-9]*)\z/;
    my $count_text = "$count";
    return 0 if length($index) > length($count_text);
    return 0 if length($index) == length($count_text) && $index ge $count_text;
    return 1;
}

sub nodes {
    my ($self) = @_;
    my $state = $DOCUMENT_STATE_FOR->($self);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return [ map { _copy_record($_) } @{$state->{nodes}} ];
}

sub attributes {
    my ($self) = @_;
    my $state = $DOCUMENT_STATE_FOR->($self);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return [ map { _copy_record($_) } @{$state->{attributes}} ];
}

sub node_at {
    my ($self, $index) = @_;
    my $state = $DOCUMENT_STATE_FOR->($self);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return undef if !_valid_index($index, scalar @{$state->{nodes}});
    return _copy_record($state->{nodes}[$index]);
}

sub attribute_at {
    my ($self, $index) = @_;
    my $state = $DOCUMENT_STATE_FOR->($self);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return undef if !_valid_index($index, scalar @{$state->{attributes}});
    return _copy_record($state->{attributes}[$index]);
}

sub node_count {
    my $state = $DOCUMENT_STATE_FOR->($_[0]);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return scalar @{$state->{nodes}};
}
sub attribute_count {
    my $state = $DOCUMENT_STATE_FOR->($_[0]);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return scalar @{$state->{attributes}};
}
sub root_count {
    my $state = $DOCUMENT_STATE_FOR->($_[0]);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return $state->{root_count};
}
sub first_root {
    my $state = $DOCUMENT_STATE_FOR->($_[0]);
    die 'invalid HistoricalWeb document handle' if !defined $state;
    return @{$state->{nodes}} ? 0 : -1;
}

1;
