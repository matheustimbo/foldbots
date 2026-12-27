import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// The texts that the app keeps between two runs, in one small file. On a computer the app may be open twice, and both
/// copies write to it. A change is in the file before [change] returns, which takes a few milliseconds: an app killed
/// right after has it. Only while the other copy is in the middle of a write is it written later, so that no frame waits.
final class KeptFile {
  KeptFile(this._file) : _kept = _textsAtStart(_file) {
    if (_file != null) _sweepAtStart(_file);
  }

  /// How long a write waits for the other copy, which is done in a few milliseconds. One that stands still for longer
  /// is not waited for.
  static const patience = Duration(seconds: 2);

  /// Null: there is no place to keep anything, and it lasts until the app closes.
  final File? _file;
  final Map<String, String> _kept;

  /// What this copy of the app changed and is not in the file. Null: forgotten.
  var _unwritten = <String, String?>{};

  /// What each of those that are forgotten has to be in the file, for it to go.
  final _onlyIf = <String, String>{};

  /// Whether the other copy stood still for [patience] and was not heard of since: then no write waits for it again.
  bool _isOtherStill = false;
  Future<void>? _writing;

  /// What the file had under each of the unwritten as it was changed here.
  final _over = <String, String?>{};

  /// What the file has under [key] now, which another copy may have changed since this one read it. What waits for that
  /// copy to end a write is as good as there. What the system refused is tried again first. It throws when the file
  /// cannot be read now.
  String? stored(String key) {
    final file = _file;
    if (file == null) return _kept[key];
    if (_writing != null && _unwritten.containsKey(key)) return _kept[key];
    if (_writing == null && _unwritten.isNotEmpty) _write(file);
    return _textsIn(file.readAsStringSync)?[key];
  }

  /// Ends when every change until now is in the file, or could not be written.
  Future<void> get written async {
    while (_writing != null) {
      await _writing;
    }
  }

  String? read(String key) => _kept[key];

  /// Changes [key] for [read] and in the file. Null: forgets it, and with [ifIs] only while the file has that.
  void change(String key, String? value, {String? ifIs}) {
    _apply({key: value}, _kept);
    if (_file == null) return;
    // One that waits keeps what it was first made over: nobody saw the file since.
    if (_writing == null || !_unwritten.containsKey(key)) _over[key] = _nowIn(_file, key);
    _unwritten[key] = value;
    ifIs == null ? _onlyIf.remove(key) : _onlyIf[key] = ifIs;
    if (_writing != null) return; // It goes with the write that waits for the other copy.
    if (!_write(_file)) _writing = _writeLater(_file).whenComplete(() => _writing = null);
  }

  /// Asks again and again: a lock that is waited for in the system cannot be given up.
  Future<void> _writeLater(File file) async {
    final waited = Stopwatch()..start();
    do {
      await Future<void>.delayed(const Duration(milliseconds: 5));
      _isOtherStill = waited.elapsed > patience;
    } while (!_write(file));
  }

  /// Writes everything unwritten, unless the other copy is in the middle of a write: then false, at once. What the
  /// system refuses to write is kept until the app closes, or until a later change can be written.
  bool _write(File file) {
    RandomAccessFile? lock;
    try {
      file.parent.createSync(recursive: true);
      var isLocked = false;
      try {
        lock = _lockOf(file).openSync(mode: FileMode.append);
        lock.lockSync();
        isLocked = true;
        _isOtherStill = false;
      } on FileSystemException catch (refused) {
        if (lock != null && _isTaken(refused) && !_isOtherStill) return false;
        // Without the lock, two changes in the same instant may lose one.
      }
      // What is forgotten is in no other file either.
      if (isLocked && _unwritten.containsValue(null)) _leftBy(file).forEach(_remove);
      _leaveNewer(file);
      _merge(file);
      _unwritten = {};
      _onlyIf.clear();
    } on FileSystemException {
      // Still unwritten.
    } finally {
      lock?.closeSync(); // Which gives the lock back too. The system does it for a copy that dies.
    }
    return true;
  }

  /// Gives up each change of a text that another copy wrote since: it stays, and this copy has it from here on.
  void _leaveNewer(File file) {
    final there = _textsIn(file.readAsStringSync) ?? const {};
    _unwritten.removeWhere((key, value) {
      final now = there[key];
      if (now == null || now == value || now == _over[key]) return false;
      _kept[key] = now;
      return true;
    });
  }

  /// What the file has under [key]. Null also when it cannot be read: then what is there later is of another copy.
  static String? _nowIn(File file, String key) {
    try {
      return _textsIn(file.readAsStringSync)?[key];
    } on FileSystemException {
      return null;
    }
  }

  /// Changes these keys alone in what the file says now: the other copy has written what this one never read.
  void _merge(File file) {
    final there = _textsIn(file.readAsStringSync);
    // What the other copy put there since stays, and this one has it from here on.
    _unwritten.removeWhere((key, _) {
      final now = there?[key];
      final stays = now != null && _onlyIf.containsKey(key) && _onlyIf[key] != now;
      if (stays) _kept[key] = now;
      return stays;
    });
    if (there != null && _unwritten.entries.every((it) => there[it.key] == it.value)) return;
    // Beside it first: an app closed halfway leaves the old file whole.
    File('${file.path}.$pid.new')
      ..writeAsStringSync(jsonEncode(_apply(_unwritten, there ?? {..._kept})))
      ..renameSync(file.path);
  }

  /// Removes what a copy that died halfway through a write left, which may be a text that was forgotten since.
  static void _sweepAtStart(File file) {
    final left = _leftBy(file);
    if (left.isEmpty) return;
    RandomAccessFile? lock;
    try {
      lock = _lockOf(file).openSync(mode: FileMode.append);
      lock.lockSync(); // Refused while the other copy writes: then one of them may be its own.
      left.forEach(_remove);
    } on FileSystemException {
      // The next start does it.
    } finally {
      lock?.closeSync();
    }
  }

  static File _lockOf(File file) => File('${file.path}.lock');

  /// The files that a write makes before it is done. Under the lock, no copy is making one.
  static List<File> _leftBy(File file) {
    try {
      return [
        for (final it in file.parent.listSync())
          if (it is File && it.path.startsWith('${file.path}.') && it.path.endsWith('.new')) it,
      ];
    } on FileSystemException {
      return const [];
    }
  }

  static void _remove(File file) {
    try {
      file.deleteSync();
    } on FileSystemException {
      // Another copy did, or the next start does.
    }
  }

  /// EAGAIN on Linux and on Apple's systems, EACCES, and ERROR_LOCK_VIOLATION on Windows.
  static bool _isTaken(FileSystemException refused) => const {11, 35, 13, 33}.contains(refused.osError?.errorCode);

  static Map<String, String> _textsAtStart(File? file) {
    try {
      return file == null ? {} : _textsIn(file.readAsStringSync) ?? {};
    } on FileSystemException {
      return {};
    }
  }

  /// Null: the first time, or a file someone broke. What the owner chooses next writes it anew. It throws when the
  /// system does not give the file now, which may be whole.
  static Map<String, String>? _textsIn(String Function() read) {
    final String text;
    try {
      text = read();
    } on PathNotFoundException {
      return null;
    } on FileSystemException catch (refused) {
      if (refused.osError == null) return null; // It is there, and is no text.
      rethrow;
    }
    try {
      return {
        for (final MapEntry(:key, :value) in (jsonDecode(text) as Map<String, Object?>).entries)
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
