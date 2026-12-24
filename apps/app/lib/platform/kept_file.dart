import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// The texts that the app keeps between two runs, in one small file. On a computer the app may be open twice, and both
/// copies write to it. Only the first read is waited for: no frame waits for a write, nor for the other copy.
final class KeptFile {
  KeptFile(this._file) : _kept = _textsIn(() => _file!.readAsStringSync()) ?? {};

  /// How long a write waits for the other copy, which is done in a few milliseconds. One that stands still for longer
  /// is not waited for.
  static const patience = Duration(seconds: 2);

  /// Null: there is no place to keep anything, and it lasts until the app closes.
  final File? _file;
  final Map<String, String> _kept;

  /// What this copy of the app changed and has not begun to write. Null: forgotten.
  var _unwritten = <String, String?>{};

  /// Whether the other copy stood still for [patience] and was not heard of since: then no write waits for it again.
  bool _isOtherStill = false;
  Future<void>? _writing;

  /// Ends when every change until now is in the file, or could not be written.
  Future<void> get written => _writing ?? Future.value();

  String? read(String key) => _kept[key];

  /// Changes [key] at once for [read], and then in the file. Null: forgets it.
  void change(String key, String? value) {
    _apply({key: value}, _kept);
    if (_file == null) return;
    _unwritten[key] = value;
    _writing ??= _writeAll(_file).whenComplete(() => _writing = null);
  }

  /// One write at a time, so they land in their order. What changes during one goes with the next.
  Future<void> _writeAll(File file) async {
    while (_unwritten.isNotEmpty) {
      final changes = _unwritten;
      _unwritten = {};
      try {
        await _write(file, changes);
      } on FileSystemException {
        final isAlone = _unwritten.isEmpty;
        _unwritten = {...changes, ..._unwritten};
        if (isAlone) return; // Kept until the app closes, or until the next change can be written.
      }
    }
  }

  /// Changes these keys alone in what the file says now: the other copy has written what this one never read.
  Future<void> _write(File file, Map<String, String?> changes) async {
    await file.parent.create(recursive: true);
    final lock = await _lock(File('${file.path}.lock'));
    try {
      String? text;
      try {
        text = await file.readAsString();
      } on FileSystemException {
        // The first time.
      }
      final there = _textsIn(() => text!);
      if (there != null && changes.entries.every((it) => there[it.key] == it.value)) return;
      // Beside it first: an app closed halfway leaves the old file whole.
      final whole = await File('${file.path}.$pid.new').writeAsString(jsonEncode(_apply(changes, there ?? {..._kept})));
      await whole.rename(file.path);
    } finally {
      await lock?.close(); // Which gives the lock back too.
    }
  }

  /// Keeps the other copy from writing between this one's read and its write. The system gives the lock back when a copy
  /// dies. Null where the system has none, or when the other copy stood still for [patience]: then two changes in the
  /// same instant may lose one.
  Future<RandomAccessFile?> _lock(File file) async {
    RandomAccessFile? opened;
    final waited = Stopwatch()..start();
    try {
      opened = await file.open(mode: FileMode.append);
      while (true) {
        try {
          await opened.lock(); // Asked again and again: one that waits in the system cannot be given up.
          _isOtherStill = false;
          return opened;
        } on FileSystemException catch (refused) {
          if (!_isTaken(refused)) rethrow;
          _isOtherStill = _isOtherStill || waited.elapsed > patience;
          if (_isOtherStill) rethrow;
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
      }
    } on FileSystemException {
      await opened?.close();
      return null;
    }
  }

  /// EAGAIN on Linux and on Apple's systems, EACCES, and ERROR_LOCK_VIOLATION on Windows.
  static bool _isTaken(FileSystemException refused) => const {11, 35, 13, 33}.contains(refused.osError?.errorCode);

  /// Null: the first time, or a file someone broke. What the owner chooses next writes it anew.
  static Map<String, String>? _textsIn(String Function() text) {
    try {
      return {
        for (final MapEntry(:key, :value) in (jsonDecode(text()) as Map<String, Object?>).entries)
          if (value is String) key: value,
      };
    } on Object {
      return null;
    }
  }

  static Map<String, String> _apply(Map<String, String?> changes, Map<String, String> texts) {
    changes.forEach((key, value) => value == null ? texts.remove(key) : texts[key] = value);
    return texts;
  }
}
