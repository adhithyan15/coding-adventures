use strict;
use warnings;
use Encode qw(decode FB_CROAK);
use JSON::PP ();
use lib 'lib';
use CodingAdventures::HistoricalWeb qw(parse_html_tags_1992);

binmode STDIN, ':raw';
binmode STDOUT, ':raw';
my $json = JSON::PP->new->canonical->utf8;
while (my $line = <STDIN>) {
    $line =~ s/\r?\n\z//;
    die "parity input must be even-length hexadecimal\n" if length($line) % 2 || $line !~ /\A[0-9a-f]*\z/;
    my $source = decode('UTF-8', pack('H*', $line), FB_CROAK);
    my $document = parse_html_tags_1992($source);
    my $nodes = $document->nodes;
    my $attributes = $document->attributes;
    my $walk;
    $walk = sub {
        my ($index) = @_;
        my $node = $nodes->[$index] or die "bad node link\n";
        return $node->{text} if $node->{kind} eq 'text';
        my %attrs;
        for my $offset (0 .. $node->{attribute_count} - 1) {
            my $attribute = $attributes->[$node->{first_attribute_index} + $offset]
                or die "bad attribute range\n";
            $attrs{$attribute->{name}} = $attribute->{value};
        }
        my @children;
        my $child = $node->{first_child_index};
        while ($child != -1) {
            push @children, $walk->($child);
            $child = $nodes->[$child]{next_sibling_index};
        }
        return { tag => $node->{tag}, attributes => \%attrs, children => \@children };
    };
    my @roots;
    my $root = $document->first_root;
    while ($root != -1) {
        push @roots, $walk->($root);
        $root = $nodes->[$root]{next_sibling_index};
    }
    print $json->encode(\@roots), "\n";
}
