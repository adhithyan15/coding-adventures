/// Regenerates `test/fixtures/char_debug_oracle.txt` from the reference
/// `{:?}` rendering (needs `rustc` on PATH).
library;

import 'dart:io';

Future<void> main() async {
  final dir = await Directory.systemTemp.createTemp('char_oracle');
  try {
    final src = File('${dir.path}/probe.rs');
    await src.writeAsString('''
fn main() {
    for i in 0..256u32 {
        let c = (i as u8) as char;
        println!("{i:02X} invalid digit {c:?} for the requested radix");
    }
}
''');
    final exe = '${dir.path}/probe';
    final build = await Process.run('rustc', ['-O', '-o', exe, src.path]);
    if (build.exitCode != 0) {
      stderr.writeln(build.stderr);
      exit(1);
    }
    final run = await Process.run(exe, []);
    if (run.exitCode != 0) exit(1);
    await File('test/fixtures/char_debug_oracle.txt')
        .writeAsString(run.stdout as String);
    stdout.writeln('regenerated char_debug_oracle.txt');
  } finally {
    await dir.delete(recursive: true);
  }
}
