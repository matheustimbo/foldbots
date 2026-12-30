import Foundation
import ImageIO
import UniformTypeIdentifiers

#if os(iOS)
import Flutter
import PhotosUI
import UIKit
#else
import Cocoa
import FlutterMacOS
#endif

/// The contract's bound for a picture that the owner sends: `uploadBytesMax` of the client.
private let sentMost = 512 << 10

/// Only the pixels of a new JPEG cross the channel. Never copy properties of
/// the source (including its GPS dictionary) into the destination.
private enum PhotoError: Error { case invalid }

/// The picture on white, for a JPEG has no transparency, and in the colours that every device knows: the profile of the
/// source would go into the JPEG with it, and may name a screen or a camera.
private func redrawn(_ picture: CGImage) -> CGImage? {
  guard let colours = CGColorSpace(name: CGColorSpace.sRGB),
        let canvas = CGContext(data: nil, width: picture.width, height: picture.height, bitsPerComponent: 8, bytesPerRow: 0,
                               space: colours, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
  else { return nil }
  let all = CGRect(x: 0, y: 0, width: picture.width, height: picture.height)
  canvas.setFillColor(CGColor(gray: 1, alpha: 1))
  canvas.fill(all)
  canvas.draw(picture, in: all)
  return canvas.makeImage()
}

private func prepare(_ data: Data) throws -> FlutterStandardTypedData {
  guard data.count <= 10 << 20,
        let source = CGImageSourceCreateWithData(data as CFData, nil),
        let type = CGImageSourceGetType(source),
        ["public.jpeg", "public.png", "com.compuserve.gif", "org.webmproject.webp",
         "public.heic", "public.heif"].contains(type as String),
        let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
        let width = info[kCGImagePropertyPixelWidth] as? Int,
        let height = info[kCGImagePropertyPixelHeight] as? Int,
        (1...16384).contains(width), (1...16384).contains(height),
        width * height <= 40_000_000 else { throw PhotoError.invalid }

  for side in [2048, 1600, 1200, 900, 640, 440] {
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: min(side, max(width, height))
    ]
    let output = NSMutableData()
    guard let small = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
          let pixels = redrawn(small),
          let destination = CGImageDestinationCreateWithData(output, UTType.jpeg.identifier as CFString, 1, nil)
    else { throw PhotoError.invalid }
    CGImageDestinationAddImage(destination, pixels, [kCGImageDestinationLossyCompressionQuality: 0.84] as CFDictionary)
    guard CGImageDestinationFinalize(destination) else { throw PhotoError.invalid }
    if output.length <= sentMost { return FlutterStandardTypedData(bytes: output as Data) }
  }
  throw PhotoError.invalid
}

private func readPhoto(_ url: URL) throws -> FlutterStandardTypedData {
  let scoped = url.startAccessingSecurityScopedResource()
  defer { if scoped { url.stopAccessingSecurityScopedResource() } }
  let properties = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
  guard properties.isRegularFile == true, let count = properties.fileSize, count <= 10 << 20
  else { throw PhotoError.invalid }
  let file = try FileHandle(forReadingFrom: url)
  defer { try? file.close() }
  return try prepare(file.read(upToCount: (10 << 20) + 1) ?? Data())
}

#if os(macOS)
/// A link that was copied is text.
private let filesOnly: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]

/// Whether a paste is of pictures and not of text. A text that was copied with a picture of it, as from a table, is text.
/// With an address too it is a picture that a browser copied, and the text is that address.
private func hasPictures(_ pasteboard: NSPasteboard) -> Bool {
  pasteboard.canReadObject(forClasses: [NSURL.self], options: filesOnly)
    || pasteboard.availableType(from: [.png]) != nil
      && (pasteboard.availableType(from: [.string]) == nil || pasteboard.availableType(from: [.URL]) != nil)
}
#endif

private final class Wait { var isOver = false }

final class Pictures: NSObject {
  private var pending: FlutterResult?
  private var left = 0

  init(messenger: FlutterBinaryMessenger) {
    super.init()
    let channel = FlutterMethodChannel(name: "foldbots/pictures", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, reply in
      #if os(macOS)
      if call.method == "hasPictures" { reply(hasPictures(NSPasteboard.general)); return }
      #endif
      guard let self = self, self.pending == nil else { reply(nil); return }
      self.pending = reply
      #if os(macOS)
      if call.method == "paste" {
        let pasteboard = NSPasteboard.general
        // The files first: with one, the pasteboard may have a picture of its icon too.
        if let urls = pasteboard.readObjects(forClasses: [NSURL.self], options: filesOnly) as? [URL], !urls.isEmpty {
          self.files(urls)
        } else if let data = pasteboard.data(forType: .png) {
          self.process { [try prepare(data)] }
        } else { self.finish([]) }
        return
      }
      #endif
      guard call.method == "choose", let args = call.arguments as? [String: Any],
            let count = args["left"] as? Int, (1...8).contains(count),
            let labels = args["labels"] as? [String], labels.count == 3 else { self.finish(nil); return }
      self.left = count
      self.choose(labels)
    }
  }

  private func finish(_ photos: [FlutterStandardTypedData]?) {
    let reply = pending
    pending = nil
    if let photos = photos { reply?(photos) }
    else { reply?(FlutterError(code: "image", message: nil, details: nil)) }
  }

  /// Finishes once, with what it is given or without: a photo that lies elsewhere may never come. On the main queue.
  private func inTime() -> ([FlutterStandardTypedData]?) -> Void {
    let wait = Wait()
    let finishes: ([FlutterStandardTypedData]?) -> Void = { photos in
      if wait.isOver { return }
      wait.isOver = true
      self.finish(photos)
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 120) { finishes(nil) }
    return finishes
  }

  private func process(_ work: @escaping () throws -> [FlutterStandardTypedData]) {
    let finishes = inTime()
    DispatchQueue.global(qos: .userInitiated).async {
      let photos = try? work()
      DispatchQueue.main.async { finishes(photos) }
    }
  }

  private func files(_ urls: [URL]) {
    guard urls.count <= 8 else { finish(nil); return }
    process { try urls.map(readPhoto) }
  }

  #if os(macOS)
  private func choose(_ labels: [String]) {
    let panel = NSOpenPanel()
    panel.allowedContentTypes = [.jpeg, .png, .gif, .webP, .heic, .heif]
    panel.allowsMultipleSelection = left > 1
    panel.begin { response in self.files(response == .OK ? panel.urls : []) }
  }
  #else
  private func choose(_ labels: [String]) {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    guard let root = scenes.first(where: { $0.activationState == .foregroundActive })?.keyWindow?.rootViewController,
          root.presentedViewController == nil else { finish(nil); return }
    let menu = UIAlertController(title: nil, message: nil, preferredStyle: .alert)
    menu.addAction(UIAlertAction(title: labels[0], style: .default) { _ in
      var options = PHPickerConfiguration()
      options.filter = .images
      options.selectionLimit = self.left
      options.preferredAssetRepresentationMode = .current
      let picker = PHPickerViewController(configuration: options)
      picker.delegate = self
      root.present(picker, animated: true)
    })
    menu.addAction(UIAlertAction(title: labels[1], style: .default) { _ in
      let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.jpeg, .png, .gif, .webP, .heic, .heif])
      picker.allowsMultipleSelection = self.left > 1
      picker.delegate = self
      root.present(picker, animated: true)
    })
    menu.addAction(UIAlertAction(title: labels[2], style: .cancel) { _ in self.finish([]) })
    root.present(menu, animated: true)
  }
  #endif
}

#if os(iOS)
extension Pictures: UIDocumentPickerDelegate, PHPickerViewControllerDelegate {
  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) { finish([]) }
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    files(urls)
  }

  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    load(results[...], [], inTime())
  }

  private func load(
    _ rest: ArraySlice<PHPickerResult>, _ photos: [FlutterStandardTypedData],
    _ finishes: @escaping ([FlutterStandardTypedData]?) -> Void
  ) {
    guard let first = rest.first else { finishes(photos); return }
    first.itemProvider.loadFileRepresentation(forTypeIdentifier: UTType.image.identifier) { url, _ in
      let photo = try? url.map(readPhoto)
      DispatchQueue.main.async {
        guard let photo = photo else { finishes(nil); return }
        self.load(rest.dropFirst(), photos + [photo], finishes)
      }
    }
  }
}
#endif
