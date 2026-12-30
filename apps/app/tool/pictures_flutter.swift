// The names of Flutter that Pictures.swift takes, for pictures_check.sh alone. Nothing is behind the channel.
import Foundation

public final class FlutterStandardTypedData {
  public let data: Data
  public init(bytes: Data) { data = bytes }
}

public typealias FlutterResult = (Any?) -> Void
public protocol FlutterBinaryMessenger {}

public final class FlutterError {
  public init(code: String, message: String?, details: Any?) {}
}

public final class FlutterMethodCall {
  public let method = ""
  public let arguments: Any? = nil
}

public final class FlutterMethodChannel {
  public init(name: String, binaryMessenger: FlutterBinaryMessenger) {}
  public func setMethodCallHandler(_ handler: ((FlutterMethodCall, @escaping FlutterResult) -> Void)?) {}
}
