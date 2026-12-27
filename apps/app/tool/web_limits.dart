import 'dart:io';

/// How many files a page has, and the bytes of all of them.
typedef PageSize = ({int files, int bytes});

/// What the service would find in [web]: it reads every file there, the compressed forms too.
PageSize measured(Directory web) {
  final sizes = [for (final file in web.listSync(recursive: true).whereType<File>()) file.lengthSync()];
  return (files: sizes.length, bytes: sizes.fold(0, (sum, size) => sum + size));
}

bool isPast(PageSize page, PageSize limits) => page.files > limits.files || page.bytes > limits.bytes;

/// The most that the service takes, from [code]: `crates/central/src/limits.rs`.
PageSize limitsIn(String code) => (files: _limit(code, 'web_files'), bytes: _limit(code, 'web_bytes'));

int _limit(String code, String name) {
  final said = RegExp('\\b$name: ([0-9][0-9_]*)(?: << ([0-9]+))?,').firstMatch(code);
  if (said == null) throw StateError('the service does not say its limit `$name` as a number');
  return int.parse(said[1]!.replaceAll('_', '')) << int.parse(said[2] ?? '0');
}
