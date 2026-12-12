use strict;
use warnings;

# Debugger-hook source line recorder for the historical-web implementation.
# Only enabled by 99-coverage.t in a subprocess; normal parser calls do not use
# tracing. It records Perl's executable lines from this package and nothing else.
package LineCovHistoricalWeb;
our (%HIT, $FILTER);
BEGIN { $FILTER = qr{(?:^|[\\/])HistoricalWeb\.pm\z} }

package DB;
sub DB {
    my (undef, $file, $line) = caller;
    $LineCovHistoricalWeb::HIT{$file}{$line} = 1
        if defined $file && $file =~ $LineCovHistoricalWeb::FILTER;
}
sub sub {
    my (undef, $file, $line) = caller;
    $LineCovHistoricalWeb::HIT{$file}{$line} = 1
        if defined $file && $file =~ $LineCovHistoricalWeb::FILTER;
    no strict 'refs';
    return &$DB::sub;
}

package LineCovHistoricalWeb;
BEGIN { $^P = 0x12 if $^P; $DB::trace = 1 }
END {
    my $out = $ENV{HWEB_LINECOV_OUT};
    if (defined $out && $^P && open my $fh, '>>', $out) {
        $^P = 0;
        no strict 'refs';
        for my $key (sort keys %main::) {
            next if $key !~ /\A_<(.*)\z/s;
            my $file = $1;
            next if $file !~ $FILTER;
            my $lines = *{"main::$key"}{ARRAY} or next;
            for my $line (1 .. $#$lines) {
                next if !defined $lines->[$line] || !($lines->[$line] + 0);
                print {$fh} join("\t", $file, $line, $HIT{$file}{$line} ? 1 : 0), "\n";
            }
        }
        close $fh;
    }
}
1;
