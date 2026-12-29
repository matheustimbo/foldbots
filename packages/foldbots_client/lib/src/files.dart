// The files that bots show in their messages: which ones each message has, and their bytes.
import 'dart:async';
import 'dart:collection';
import 'dart:typed_data';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'transport.dart';

/// The most bytes of one file (the contract's bound). A longer answer is dropped.
const fileBytesMax = 10 * 1024 * 1024;

/// The bytes of the files that were shown last, kept while the app runs.
const fileBytesHeld = 64 * 1024 * 1024;

/// Files asked for at a time. The service gives a few at once, to all devices.
const filesAtOnce = 2;

/// How often a file is asked for on its own, and the first wait, which doubles.
const fileTries = 5;
const fileFirstMs = 1000;

/// The most bytes of one picture that the owner sends (the contract's bound). A larger one is made smaller first.
const uploadBytesMax = 512 * 1024;

/// A file that did not come whole by then, or go. The longest one takes this at 0.7 Mbit/s.
const fileTimeoutMs = 120000;

/// Whole lists of files read at a time.
const fileReads = 4;

/// What the messages held show.
final class HeldFiles {
  const HeldFiles({this.byMessage = const {}, this.known = const {}});

  /// The files of each message, as last told.
  final Map<MessageId, List<MessageFile>> byMessage;

  /// The messages whose files are as the service has them, or were refused. The others are read again.
  final Set<MessageId> known;

  List<MessageFile> operator [](MessageId id) => byMessage[id] ?? const [];

  HeldFiles withFiles(MessageId id, List<MessageFile> files) =>
      HeldFiles(byMessage: byMessage.plus(id, files), known: {...known, id});

  HeldFiles withRefusal(MessageId id) =>
      HeldFiles(byMessage: byMessage, known: {...known, id});

  /// Events may have been lost: what is shown stays, and is read again.
  HeldFiles faded(Iterable<Message> shown) {
    final kept = {for (final m in shown) m.messageId};
    return HeldFiles(byMessage: byMessage.only((id, _) => kept.contains(id)));
  }
}

/// Why the bytes of a file did not come.
enum FileTrouble implements Exception {
  /// The service has no such file any more.
  gone,

  /// The service did not give it for now. The owner may ask again.
  notNow,
}

typedef FileAnswer = ({int status, Uint8List bytes});

/// Gets the bytes of files, each once, and keeps the last ones.
final class FileShelf {
  FileShelf(this._ask, this._wait);

  /// Asks the service. Null when no answer came.
  final Future<FileAnswer?> Function(FileId id, Abort abort) _ask;
  final void Function() Function(void Function() run, int ms) _wait;

  // A literal keeps its order, and the first is the one used longest ago.
  final _held = <FileId, Uint8List>{};
  int _bytes = 0;
  final _coming = <FileId, Future<Uint8List>>{};
  final _queue = Queue<Completer<void>>();
  int _asking = 0;
  Abort _abort = Abort();

  /// The bytes, when they are here.
  Uint8List? here(FileId id) {
    final bytes = _held.remove(id);
    if (bytes != null) _held[id] = bytes;
    return bytes;
  }

  /// Keeps the bytes of a file that came from this device.
  void put(FileId id, Uint8List bytes) {
    if (here(id) == null) _keep(id, bytes);
  }

  /// Fails with a [FileTrouble].
  Future<Uint8List> get(FileId id) {
    if (here(id) case final bytes?) return Future.value(bytes);
    if (_coming[id] case final coming?) return coming;
    final abort = _abort;
    final coming = _coming[id] = _get(id, abort);
    void over() {
      if (identical(_coming[id], coming)) _coming.remove(id);
    }

    coming.then((_) => over(), onError: (_) => over());
    return coming;
  }

  /// Drops all, and gives up what is on its way.
  void clear() {
    _held.clear();
    _bytes = 0;
    _coming.clear();
    final abort = _abort;
    _abort = Abort();
    abort.give();
  }

  Future<Uint8List> _get(FileId id, Abort abort) async {
    for (var tries = 1; ; tries++) {
      final answer = await _inTurn(
        () async => abort.isGiven ? null : await _ask(id, abort),
      );
      if (abort.isGiven) throw FileTrouble.notNow;
      switch (answer) {
        case (status: 200, :final bytes) when bytes.length <= fileBytesMax:
          _keep(id, bytes);
          return bytes;
        case (status: 404, bytes: _):
          throw FileTrouble.gone;
        // Busy, or not there for a moment.
        case null || (status: 503, bytes: _) when tries < fileTries:
          await _pause(fileFirstMs << (tries - 1), abort);
        case _:
          throw FileTrouble.notNow;
      }
    }
  }

  Future<void> _pause(int ms, Abort abort) {
    final over = Completer<void>();
    void end() {
      if (!over.isCompleted) over.complete();
    }

    final cancel = _wait(end, ms);
    abort.onGiven(() {
      cancel();
      end();
    });
    return over.future;
  }

  Future<T> _inTurn<T>(Future<T> Function() run) async {
    if (_asking >= filesAtOnce) {
      final turn = Completer<void>();
      _queue.add(turn);
      await turn.future; // whoever ends gives its place, so the count stays
    } else {
      _asking++;
    }
    try {
      return await run();
    } finally {
      if (_queue.isEmpty) {
        _asking--;
      } else {
        _queue.removeFirst().complete();
      }
    }
  }

  void _keep(FileId id, Uint8List bytes) {
    _held[id] = bytes;
    _bytes += bytes.length;
    while (_bytes > fileBytesHeld) {
      _bytes -= _held.remove(_held.keys.first)!.length;
    }
  }
}
