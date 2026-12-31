use strict;
use warnings;
use Test2::V0;

use CodingAdventures::Graph;

# The model owns numbered vertices and undirected edge pairs.  Its union-find
# oracle never asks Graph for neighbors or inspects production DFS state.
sub cycle_oracle {
    my ($size, $edges) = @_;
    my @parent = 0 .. $size - 1;
    for my $edge (@$edges) {
        my ($left, $right) = @$edge;
        my $left_root = $left;
        $left_root = $parent[$left_root] while $parent[$left_root] != $left_root;
        my $right_root = $right;
        $right_root = $parent[$right_root] while $parent[$right_root] != $right_root;
        return 1 if $left_root == $right_root;
        $parent[$left_root] = $right_root;
    }
    return 0;
}

sub accepts {
    my ($expected, $actual) = @_;
    return $expected == $actual;
}

sub possible_edges {
    my ($size) = @_;
    my @pairs;
    for my $left (0 .. $size - 1) {
        for my $right ($left .. $size - 1) {
            push @pairs, [$left, $right];
        }
    }
    return \@pairs;
}

for my $repr (qw(adjacency_list adjacency_matrix)) {
    my $graph = CodingAdventures::Graph->new(repr => $repr);
    ok(!$graph->has_cycle, "$repr empty graph");
    $graph->add_node('');
    $graph->add_node('0');
    ok(!$graph->has_cycle, "$repr isolated false-looking labels");
    $graph->add_edge('', '0', 0);
    $graph->add_edge('0', '2', 0);
    ok(!$graph->has_cycle, "$repr zero-weight path");
    $graph->add_edge('2', '', 0);
    ok($graph->has_cycle, "$repr triangle through empty label");
    $graph->remove_edge('2', '');
    ok(!$graph->has_cycle, "$repr removal restores path");
    $graph->add_edge('2', '2', 0);
    ok($graph->has_cycle, "$repr zero-weight self-loop");
    $graph->remove_edge('2', '2');
    ok(!$graph->has_cycle, "$repr self-loop removal");

    my $even = CodingAdventures::Graph->new(repr => $repr);
    $even->add_edge('A', 'B');
    $even->add_edge('B', 'C');
    $even->add_edge('C', 'D');
    $even->add_edge('D', 'A');
    ok($even->has_cycle, "$repr even cycle");

    my $disconnected = CodingAdventures::Graph->new(repr => $repr);
    $disconnected->add_edge('A', 'B');
    $disconnected->add_edge('X', 'Y');
    $disconnected->add_edge('Y', 'Z');
    $disconnected->add_edge('Z', 'X');
    ok($disconnected->has_cycle, "$repr cycle in later component");

    $graph->set_graph_property('name', 'read-only-control');
    $graph->set_node_property('0', 'kind', 'middle');
    $graph->set_edge_property('', '0', 'kind', 'zero');
    my $nodes = $graph->nodes;
    my $edges = $graph->edges;
    my $graph_properties = $graph->graph_properties;
    my $node_properties = $graph->node_properties('0');
    my $edge_properties = $graph->edge_properties('', '0');
    ok(!$graph->has_cycle && !$graph->has_cycle, "$repr repeated read");
    is($graph->nodes, $nodes, "$repr nodes unchanged");
    is($graph->edges, $edges, "$repr edges unchanged");
    is($graph->graph_properties, $graph_properties, "$repr graph properties unchanged");
    is($graph->node_properties('0'), $node_properties, "$repr node properties unchanged");
    is($graph->edge_properties('', '0'), $edge_properties, "$repr edge properties unchanged");
}

# Four vertices have ten possible pairs including loops.  The sum of
# 2^(n(n+1)/2) over n=0..4 is 1,099 edge subsets per representation.
for my $size (0 .. 4) {
    my $pairs = possible_edges($size);
    for my $mask (0 .. (1 << @$pairs) - 1) {
        my @model_edges;
        for my $index (0 .. $#$pairs) {
            push @model_edges, $pairs->[$index] if $mask & (1 << $index);
        }
        my $expected = cycle_oracle($size, \@model_edges);
        for my $repr (qw(adjacency_list adjacency_matrix)) {
            my $graph = CodingAdventures::Graph->new(repr => $repr);
            $graph->add_node("v$_") for 0 .. $size - 1;
            for my $edge (@model_edges) {
                my ($left, $right) = @$edge;
                $graph->add_edge("v$left", "v$right", ($left + $right) % 2);
            }
            ok(accepts($expected, $graph->has_cycle),
                "$repr union-find size=$size mask=$mask");
        }
    }
}

for my $repr (qw(adjacency_list adjacency_matrix)) {
    my $pairs = possible_edges(4);
    for my $seed (1 .. 32) {
        my $state = $seed;
        my %active;
        my @history;
        my $graph = CodingAdventures::Graph->new(repr => $repr);
        $graph->add_node("v$_") for 0 .. 3;
        for my $step (1 .. 32) {
            $state = (1_664_525 * $state + 1_013_904_223) & 0xffff_ffff;
            my ($left, $right) = @{ $pairs->[ $state % @$pairs ] };
            my $key = "$left:$right";
            if (($state >> 16) & 1) {
                if (delete $active{$key}) {
                    $graph->remove_edge("v$left", "v$right");
                    push @history, "-$key";
                } else {
                    push @history, "-absent:$key";
                }
            } else {
                $active{$key} = [$left, $right];
                $graph->add_edge("v$left", "v$right", $step % 2);
                push @history, "+$key";
            }
            my @model_edges = values %active;
            my $expected = cycle_oracle(4, \@model_edges);
            ok(accepts($expected, $graph->has_cycle),
                "$repr replay seed=$seed step=$step history=" . join(',', @history));
        }
    }
}

for my $repr (qw(adjacency_list adjacency_matrix)) {
    my $triangle = CodingAdventures::Graph->new(repr => $repr);
    $triangle->add_edge('v0', 'v1');
    $triangle->add_edge('v1', 'v2');
    $triangle->add_edge('v0', 'v2');
    my $expected = cycle_oracle(3, [[0, 1], [1, 2], [0, 2]]);
    ok(accepts($expected, $triangle->has_cycle), "$repr actual triangle accepted");
    ok(!accepts($expected, 0), "$repr fabricated wrong false rejected by same checker");

    my $depth = $repr eq 'adjacency_list' ? 8_192 : 128;
    my $path = CodingAdventures::Graph->new(repr => $repr);
    $path->add_edge("n$_", 'n' . ($_ + 1), 0) for 0 .. $depth - 1;
    ok(!$path->has_cycle, "$repr deep zero-weight path of $depth edges");
    $path->add_edge('n0', 'n2', 0);
    ok($path->has_cycle, "$repr deep path with near-root triangle");
    $path->remove_edge('n0', 'n2');
    ok(!$path->has_cycle, "$repr deep path restored");
}

done_testing;
