import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';
import 'package:web/web.dart' as web;

import 'credential.dart';

/// The key of this browser, one for all its tabs: two keys in one browser would shut one of its tabs
/// out, for they share the cookie, which is good only beside the key it was given for. The same
/// place as the React app's, so a browser that is in stays in.
///
/// In IndexedDB, where one transaction reads and writes, and those of other tabs wait for it.
/// `localStorage` has no such step, and the browser's locks do not give it one: a tab may read there
/// what another replaced before it let go.
///
/// The database is of the page's own origin, and no page of another reaches it. The service that
/// gave the page has the key named `own`, and any other a key of its own.
final class BrowserCredentialStore implements CredentialStore {
  const BrowserCredentialStore();
  static const _database = 'foldbots';
  static const _keys = 'key';

  @override
  Future<ClientKey> settle(String service, ClientKey offered) {
    final slot = (service == web.window.location.origin ? 'own' : service).toJS;
    final settled = Completer<ClientKey>();
    void fail(web.DOMException? error) {
      if (!settled.isCompleted) {
        settled.completeError(StateError(error?.message ?? 'not kept'));
      }
    }

    final opening = web.window.indexedDB.open(_database, 1);
    opening
      ..onupgradeneeded = ((web.Event _) {
        (opening.result! as web.IDBDatabase).createObjectStore(_keys);
      }).toJS
      ..onerror = ((web.Event _) => fail(opening.error)).toJS
      ..onsuccess = ((web.Event _) {
        final database = opening.result! as web.IDBDatabase;
        final turn = database.transaction(
          _keys.toJS,
          'readwrite',
          web.IDBTransactionOptions(durability: 'strict'),
        );
        final keys = turn.objectStore(_keys);
        final reading = keys.get(slot);
        var key = offered;
        reading.onsuccess = ((web.Event _) {
          final kept = reading.result;
          final text = kept.isA<JSString>() ? (kept! as JSString).toDart : null;
          if (isClientKey(text)) {
            key = ClientKey(text!);
          } else {
            keys.put(offered.value.toJS, slot);
          }
        }).toJS;
        turn
          // Only now is it kept: what was written may still be undone before.
          ..oncomplete = ((web.Event _) {
            database.close();
            if (!settled.isCompleted) settled.complete(key);
          }).toJS
          ..onabort = ((web.Event _) {
            database.close();
            fail(turn.error);
          }).toJS;
      }).toJS;
    return settled.future;
  }

  /// The browser holds it in a cookie that no script reads.
  @override
  Future<DeviceToken?> readToken(String service) async => null;

  /// The service gives a page none.
  @override
  Future<void> writeToken(String service, DeviceToken token) =>
      Future.error(StateError('a page keeps no token'));
}

/// How long a tab waits for its turn: longer than another takes to ask three times and hear nothing.
const _turnWaitMs = 60000;

/// Runs [run] in one tab of this browser at a time: for `EntryOptions.inTurn`. The tabs share one
/// cookie: of two that use a link at once, the credential that is still good could reach the browser
/// before the one it replaced.
Future<T> oneTabAtATime<T>(Future<T> Function() run) async {
  // A browser has no locks in a page that did not come over HTTPS or from the computer itself.
  if (!web.window.navigator.has('locks')) return run();
  final result = Completer<T>();
  // It can fail before the lock is let go, when nobody waits for it yet.
  result.future.ignore();
  final turn = web.window.navigator.locks.request(
    'foldbots.entry',
    web.LockOptions(signal: web.AbortSignal.timeout(_turnWaitMs)),
    ((JSAny? _) {
      Future<JSAny?> hold() async {
        try {
          result.complete(await run());
        } on Object catch (error, stack) {
          result.completeError(error, stack);
        }
        return null;
      }

      return hold().toJS;
    }).toJS,
  );
  try {
    await turn.toDart;
  } on Object catch (error, stack) {
    if (!result.isCompleted) result.completeError(error, stack);
  }
  return result.future;
}
