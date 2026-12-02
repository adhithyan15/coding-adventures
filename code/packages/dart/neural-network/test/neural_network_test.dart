import 'dart:io';

import 'package:coding_adventures_neural_network/coding_adventures_neural_network.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('neural-network/builds-tiny-weighted-graph', (ctx) {
      final graph = createNeuralGraph('tiny');
      addInput(graph, 'x0');
      addInput(graph, 'x1');
      addConstant(graph, 'bias', 1.0);
      addWeightedSum(graph, 'sum', const [
        WeightedInput('x0', 0.25, edgeId: 'x0_to_sum'),
        WeightedInput('x1', 0.75, edgeId: 'x1_to_sum'),
        WeightedInput('bias', -1.0, edgeId: 'bias_to_sum'),
      ]);
      addActivation(graph, 'relu', 'sum', 'relu', edgeId: 'sum_to_relu');
      addOutput(
        graph,
        'out',
        'relu',
        outputName: 'prediction',
        edgeId: 'relu_to_out',
      );
      expect(graph.incomingEdges('sum')).toHaveLength(3);
      expect(graph.topologicalSort().last).toBe('out');
      return const Pass();
    })
    ..add('neural-network/xor-network-has-hidden-output-edge', (ctx) {
      final network = createXorNetwork();
      expect(
        network.graph.edges.any((edge) => edge.id == 'h_or_to_out'),
      ).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
