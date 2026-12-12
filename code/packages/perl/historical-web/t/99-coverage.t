use strict;
use warnings;
use Test::More;
use File::Temp qw(tempfile);

my ($cov_fh, $cov_path) = tempfile('hweb-perl-linecov-XXXXXX', TMPDIR => 1, UNLINK => 1);
close $cov_fh;
my ($log_fh, $log_path) = tempfile('hweb-perl-tests-XXXXXX', TMPDIR => 1, UNLINK => 1);
close $log_fh;
my @tests = grep { $_ !~ m{(?:^|[\\/])99-coverage\.t\z} } glob('t/*.t');
ok(@tests, 'coverage runner found package test files') or BAIL_OUT('no package tests to instrument');

local $ENV{HWEB_LINECOV_OUT} = $cov_path;
local $ENV{HWEB_COVERAGE} = 1;
local $ENV{PERL5DB} = q{BEGIN { require "./t/lib/LineCovHistoricalWeb.pm" }};
my $run_status = 0;
{
    open my $log, '>', $log_path or BAIL_OUT("cannot create test log: $!");
    open my $saved_stdout, '>&', \*STDOUT or BAIL_OUT("cannot save stdout: $!");
    open my $saved_stderr, '>&', \*STDERR or BAIL_OUT("cannot save stderr: $!");
    open STDOUT, '>&', $log or BAIL_OUT("cannot redirect stdout: $!");
    open STDERR, '>&', $log or BAIL_OUT("cannot redirect stderr: $!");
    for my $test (@tests) {
        my $status = system($^X, '-d', '-Ilib', '-I../test-bootstrap/lib', '-It/lib', $test);
        if ($status != 0) { $run_status = $status; last }
    }
    open STDOUT, '>&', $saved_stdout or BAIL_OUT("cannot restore stdout: $!");
    open STDERR, '>&', $saved_stderr or BAIL_OUT("cannot restore stderr: $!");
}
ok($run_status == 0, 'all tests pass under Perl line tracing')
  or do {
      open my $log, '<', $log_path;
      local $/;
      diag(<$log> // 'instrumented child produced no output');
  };
BAIL_OUT('instrumented tests failed') if $run_status != 0;

open my $cov, '<', $cov_path or BAIL_OUT("line recorder wrote no report: $!");
my (%lines, %hits);
while (my $row = <$cov>) {
    chomp $row;
    my ($file, $line, $hit) = split /\t/, $row;
    BAIL_OUT("malformed coverage row: $row") if !defined($hit) || $line !~ /\A[0-9]+\z/ || $hit !~ /\A[01]\z/;
    $lines{$file}{$line} = 1;
    $hits{$file}{$line} ||= $hit;
}
close $cov;
my $total = 0;
my $covered = 0;
for my $file (sort keys %lines) {
    my $n = scalar keys %{$lines{$file}};
    my $c = scalar grep { $hits{$file}{$_} } keys %{$lines{$file}};
    $total += $n;
    $covered += $c;
    diag(sprintf('%s: %d/%d executable lines', $file, $c, $n));
    if ($c < $n) {
        my @missing = sort { $a <=> $b } grep { !$hits{$file}{$_} } keys %{$lines{$file}};
        diag('uncovered executable lines: ' . join(', ', @missing));
    }
}
BAIL_OUT('coverage report contains no production source lines') if !$total;
my $percent = 100 * $covered / $total;
diag(sprintf('historical-web Perl line coverage %.2f%% (%d/%d)', $percent, $covered, $total));
my $threshold = defined($ENV{HWEB_LINECOV_MIN}) ? $ENV{HWEB_LINECOV_MIN} : 94;
BAIL_OUT('coverage threshold must be numeric') if $threshold !~ /\A[0-9]+(?:\.[0-9]+)?\z/;
BAIL_OUT('coverage threshold must be between 94 and 100') if $threshold < 94 || $threshold > 100;
ok($percent >= $threshold, "production package executable-line coverage meets $threshold% gate");
done_testing();
