import Flutter
import Foundation
import Security

/// iOS: the Keychain, for `lib/platform/safe/safe_place.dart`. One generic password for each service. What it sets:
///
/// - `kSecAttrService` is `dev.foldbots.app.credential`, or `dev.foldbots.app.trial` in a build that is not a release:
///   what a trial keeps is never taken for the real one. `kSecAttrAccount` is the origin of the service.
/// - `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`. "This device only": a backup that is restored on another device
///   does not have it. "After first unlock", and not "when unlocked": the system may start or wake the app while the
///   phone is locked in the owner's pocket, and that is no reason to say that the login cannot be read.
/// - `kSecAttrSynchronizable` is false: it does not go to iCloud. All the queries ask for that kind alone.
/// - No access group and no access control: the item is of this app, and it asks for no face and no code.
///
/// An item that is there is updated in place and never deleted first. An item that is not there is no error, and any
/// other answer is one. Only the number of an error is told.
final class SafePlace {
  private let queue = DispatchQueue(label: "dev.foldbots.app.safe")
  private let channel: FlutterMethodChannel

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "dev.foldbots.app/safe", binaryMessenger: messenger)
    // The Keychain may take a while, and nothing on screen waits for it.
    channel.setMethodCallHandler { [queue] call, result in
      queue.async {
        let answer = SafePlace.answer(call)
        DispatchQueue.main.async { result(answer) }
      }
    }
  }

  private static func answer(_ call: FlutterMethodCall) -> Any? {
    guard let said = call.arguments as? [String: Any], let service = said["service"] as? String,
      let trial = said["trial"] as? Bool
    else { return failure(errSecParam) }
    let item: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword,
      kSecAttrService: trial ? "dev.foldbots.app.trial" : "dev.foldbots.app.credential",
      kSecAttrAccount: service,
      kSecAttrSynchronizable: false,
    ]
    switch call.method {
    case "read":
      var found: CFTypeRef?
      let asked = item.merging([kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]) { $1 }
      let status = SecItemCopyMatching(asked as CFDictionary, &found)
      if status == errSecItemNotFound { return nil }
      guard status == errSecSuccess else { return failure(status) }
      guard let data = found as? Data, let text = String(data: data, encoding: .utf8) else { return failure(errSecDecode) }
      return text
    case "write":
      guard let text = said["text"] as? String else { return failure(errSecParam) }
      let value: [CFString: Any] = [
        kSecValueData: Data(text.utf8),
        kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
      ]
      var status = SecItemUpdate(item as CFDictionary, value as CFDictionary)
      if status == errSecItemNotFound { status = SecItemAdd(item.merging(value) { $1 } as CFDictionary, nil) }
      return status == errSecSuccess ? nil : failure(status)
    case "forget":
      let status = SecItemDelete(item as CFDictionary)
      return status == errSecSuccess || status == errSecItemNotFound ? nil : failure(status)
    default:
      return FlutterMethodNotImplemented
    }
  }

  private static func failure(_ status: OSStatus) -> FlutterError {
    // A build with no identity of its own has no Keychain.
    FlutterError(code: status == errSecMissingEntitlement ? "noPlace" : "shut", message: nil, details: Int(status))
  }
}
