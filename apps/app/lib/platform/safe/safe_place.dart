import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'secret_service.dart';

/// The one text that this device keeps in its safe place for each service: who it is there, and its login. The service
/// is named by its origin. What fails throws a [SafeFailure], and a text that is not there is null: the two are never
/// taken for each other, for a place that did not open is no reason to forget what is in it.
abstract interface class SafePlace {
  Future<String?> read(String service);

  /// Done only once it would still be there after the device lost its power.
  Future<void> write(String service, String text);

  /// Done once nothing is there. It was not there before, or it is gone.
  Future<void> forget(String service);
}

enum SafeTrouble {
  /// This device has no safe place for this app, and will have none by trying again.
  noPlace,

  /// It has one, which did not open or did not do what was asked: it may be locked.
  shut,
}

/// It has no text of what is kept, nor of what the system said: only its number there.
final class SafeFailure implements Exception {
  const SafeFailure(this.trouble, [this.code]);
  final SafeTrouble trouble;
  final int? code;

  @override
  String toString() => 'SafeFailure(${trouble.name}, $code)';
}

/// The safe place of [system].
SafePlace safePlaceOf(String system) => switch (system) {
  'ios' || 'macos' || 'android' => const ChannelPlace(),
  'linux' => const SecretServicePlace(),
  // Windows has the Credential Manager, which is still to be used here.
  _ => const NoPlace(),
};

SafePlace thisSafePlace() => safePlaceOf(Platform.operatingSystem);

/// A build that is not for the owner keeps what it keeps under a name of its own, which is never the real one's.
const isTrial = !kReleaseMode;

/// The Keychain and the Android Keystore: `SafePlace.swift` and `SafePlace.kt` of each system's runner.
final class ChannelPlace implements SafePlace {
  const ChannelPlace();
  static const _channel = MethodChannel('dev.foldbots.app/safe');

  @override
  Future<String?> read(String service) => _ask('read', service);
  @override
  Future<void> write(String service, String text) => _ask('write', service, text);
  @override
  Future<void> forget(String service) => _ask('forget', service);

  Future<String?> _ask(String what, String service, [String? text]) async {
    try {
      return await _channel.invokeMethod<String>(what, {'service': service, 'trial': isTrial, 'text': ?text});
    } on PlatformException catch (failed) {
      final code = failed.details;
      throw SafeFailure(
        failed.code == SafeTrouble.noPlace.name ? SafeTrouble.noPlace : SafeTrouble.shut,
        code is int ? code : null,
      );
    } on MissingPluginException {
      throw const SafeFailure(SafeTrouble.noPlace);
    }
  }
}

final class NoPlace implements SafePlace {
  const NoPlace();
  static Future<Never> _none() => Future.error(const SafeFailure(SafeTrouble.noPlace));

  @override
  Future<String?> read(String service) => _none();
  @override
  Future<void> write(String service, String text) => _none();
  @override
  Future<void> forget(String service) => _none();
}
