import 'constants.dart';
import 'program.dart';

abstract final class BrainfuckInterpreter {
  static BrainfuckResult run(
    String source, {
    List<int> input = const <int>[],
    int maxSteps = defaultMaxSteps,
    int maxOutputBytes = defaultMaxOutputBytes,
  }) =>
      BrainfuckProgram.compile(source).execute(
        input: input,
        maxSteps: maxSteps,
        maxOutputBytes: maxOutputBytes,
      );
}
