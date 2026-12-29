import FlutterMacOS
import Foundation
import Security

/// macOS: the Keychain, for `lib/platform/safe/safe_place.dart`. One generic password for each service.
///
/// A release build uses the data protection keychain and no other (`kSecUseDataProtectionKeychain`): the one that iOS has,
/// where the system itself holds the items of an app apart by who signed it. What it sets there:
///
/// - `kSecAttrService` is `dev.foldbots.app.credential`, and `kSecAttrAccount` the origin of the service.
/// - `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`: a backup or a copy of the disk on another Mac does not have it,
///   and it can be read while the screen is locked.
/// - `kSecAttrSynchronizable` is false: it does not go to iCloud.
///
/// That keychain is there only for a build that has an application identifier or a keychain access group
/// (`com.apple.application-identifier`, `keychain-access-groups`). A signature of a team is not enough: both entitlements
/// need a provisioning profile that allows them. `Release.entitlements` has neither, for it would name the team: the app that
/// goes to TestFlight gets the first when it is signed (`docs/testflight.md`). A release that is built in another way
/// keeps nothing, and the app says so, also when a read answers "not found" and only the write is refused.
/// It never goes to the login keychain instead, which holds an item apart by a list of programs and goes with the disk.
///
/// A trial, which is any build but a release, has no team. It uses the login keychain, under `dev.foldbots.app.trial`:
/// what it keeps is never taken for the real one. The system is told to ask nothing of whoever sits there
/// (`SecKeychainSetUserInteractionAllowed`): what would open a question for a password fails.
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
    var item: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrAccount: service]
    var kept: [CFString: Any] = [:]
    if trial {
      let silent = SecKeychainSetUserInteractionAllowed(false)
      guard silent == errSecSuccess else { return failure(silent) }
      item[kSecAttrService] = "dev.foldbots.app.trial"
    } else {
      item[kSecAttrService] = "dev.foldbots.app.credential"
      item[kSecUseDataProtectionKeychain] = true
      item[kSecAttrSynchronizable] = false
      kept[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    }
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
      kept[kSecValueData] = Data(text.utf8)
      var status = SecItemUpdate(item as CFDictionary, kept as CFDictionary)
      if status == errSecItemNotFound { status = SecItemAdd(item.merging(kept) { $1 } as CFDictionary, nil) }
      return status == errSecSuccess ? nil : failure(status)
    case "forget":
      let status = SecItemDelete(item as CFDictionary)
      return status == errSecSuccess || status == errSecItemNotFound ? nil : failure(status)
    default:
      return FlutterMethodNotImplemented
    }
  }

  private static func failure(_ status: OSStatus) -> FlutterError {
    FlutterError(code: status == errSecMissingEntitlement ? "noPlace" : "shut", message: nil, details: Int(status))
  }
}
