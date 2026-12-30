// The cases of pictures_check.sh, which puts them after Pictures.swift in one file.
//
// test/platform/photos has one picture three times. marked.jpg and marked.heic have a place (GPS and XMP), and the word
// MARKED in the camera, its serial numbers, the owner, the comments, the IPTC city and the name of the colour profile, as
// far as each kind has them. marked.jpg has a small picture of itself too. plain.jpg says how it is turned and nothing else.

private var failed = false
private func expect(_ holds: Bool, _ what: String) {
  print(holds ? "ok   \(what)" : "FAIL \(what)")
  if !holds { failed = true }
}

private let photos = URL(fileURLWithPath: CommandLine.arguments[1])
private let made = URL(fileURLWithPath: CommandLine.arguments[2])

private func leaves(_ url: URL) -> Data? { (try? readPhoto(url))?.data }

private func file(_ name: String, _ data: Data) -> URL {
  let url = made.appendingPathComponent(name)
  do { try data.write(to: url) } catch { fatalError("cannot write \(name)") }
  return url
}

private func properties(_ data: Data) -> [String: Any] {
  guard let source = CGImageSourceCreateWithData(data as CFData, nil),
        let all = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any] else { return [:] }
  return all
}

private func hasPlace(_ data: Data) -> Bool { properties(data)[kCGImagePropertyGPSDictionary as String] != nil }

private func hasMark(_ data: Data) -> Bool {
  [String.Encoding.utf8, .utf16BigEndian, .utf16LittleEndian].contains { data.range(of: "MARKED".data(using: $0)!) != nil }
}

/// All that a JPEG says beside its pixels: its application segments and comments, up to where the pixels begin. Nil when
/// it is no whole JPEG, or something comes after its end.
private func said(_ data: Data) -> [Data]? {
  let bytes = [UInt8](data)
  guard bytes.starts(with: [0xFF, 0xD8]), bytes.suffix(2) == [0xFF, 0xD9] else { return nil }
  var found: [Data] = []
  var at = 2
  while at + 4 <= bytes.count, bytes[at] == 0xFF {
    let mark = bytes[at + 1]
    let end = at + 2 + Int(bytes[at + 2]) << 8 + Int(bytes[at + 3])
    guard end <= bytes.count else { return nil }
    if (0xE0...0xEF).contains(mark) || mark == 0xFE { found.append(Data(bytes[at..<end])) }
    if mark == 0xDA { return found }
    at = end
  }
  return nil
}

/// A picture of one grey, in a file of that kind.
private func grey(_ width: Int, _ height: Int, _ type: UTType) -> Data {
  let data = NSMutableData()
  guard let canvas = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                               space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue),
        let picture = canvas.makeImage(),
        let destination = CGImageDestinationCreateWithData(data, type.identifier as CFString, 1, nil)
  else { fatalError("cannot make a picture") }
  CGImageDestinationAddImage(destination, picture, nil)
  guard CGImageDestinationFinalize(destination) else { fatalError("cannot write a picture") }
  return data as Data
}

private let plain = leaves(photos.appendingPathComponent("plain.jpg"))
private let plainSays = plain.flatMap(said)
expect(plainSays != nil, "a photo leaves as a JPEG")

for name in ["marked.jpg", "marked.heic"] {
  let url = photos.appendingPathComponent(name)
  // What the cases look for has to be found where it is, or they would hold for nothing.
  let before = (try? Data(contentsOf: url)) ?? Data()
  expect(hasPlace(before) && hasMark(before), "\(name) has a place and the mark before")
  guard let after = leaves(url) else { expect(false, "\(name) leaves"); continue }
  expect(!hasPlace(after), "\(name) leaves with no place")
  expect(!hasMark(after), "\(name) leaves with nothing that has the mark")
  // This holds for all that this Mac writes in a JPEG by itself, and for all that nobody thought of here.
  expect(plainSays != nil && said(after) == plainSays, "\(name) leaves saying what the same picture says that had nothing to say")
  let now = properties(after)
  expect(now["PixelWidth"] as? Int == 64 && now["PixelHeight"] as? Int == 128, "\(name) leaves upright and whole")
}

// The limits, each with what is just within it: so that it is the limit which refuses the other.
private let small = (try? Data(contentsOf: photos.appendingPathComponent("plain.jpg"))) ?? Data()
private func padded(_ bytes: Int) -> Data { small + Data(count: bytes - small.count) }
expect(leaves(file("most.jpg", padded(10 << 20))) != nil, "a file of 10 MiB leaves")
expect(leaves(file("more.jpg", padded(10 << 20 + 1))) == nil, "a file of a byte more does not")
expect(leaves(file("most.png", grey(8000, 5000, .png))) != nil, "a picture of 40 megapixels leaves")
expect(leaves(file("more.png", grey(8000, 5001, .png))) == nil, "a picture of a row more does not")
expect(leaves(file("wide.png", grey(16384, 64, .png))) != nil, "a picture 16,384 wide leaves")
expect(leaves(file("wider.png", grey(16385, 64, .png))) == nil, "a picture a column wider does not")

expect(leaves(file("words.jpg", Data("no picture".utf8))) == nil, "words with the name of a picture do not leave")
expect(leaves(file("empty.jpg", Data())) == nil, "an empty file does not leave")
expect(leaves(file("cut.jpg", Data(small.prefix(20)))) == nil, "the start of a picture does not leave")
expect(leaves(file("other.png", grey(8, 8, .tiff))) == nil, "a kind that is not on the list does not leave")
expect(leaves(made) == nil, "a folder does not leave")

/// Whether a paste is of pictures, with that on a pasteboard of its own.
private func pastes(_ items: [NSPasteboard.PasteboardType: Data]) -> Bool {
  let pasteboard = NSPasteboard.withUniqueName()
  defer { pasteboard.releaseGlobally() }
  pasteboard.declareTypes(Array(items.keys), owner: nil)
  for (type, data) in items { pasteboard.setData(data, forType: type) }
  return hasPictures(pasteboard)
}

private let words = Data("https://example.org/a.png".utf8)
private let picture = grey(8, 8, .png)
expect(pastes([.png: picture]), "a copied picture is pasted as a picture")
expect(pastes([.png: picture, .URL: words, .string: words]), "so is one that a browser copied with its address")
expect(!pastes([.png: picture, .string: words]), "a text with a picture of it is pasted as text")
expect(!pastes([.URL: words, .string: words]), "a copied link is pasted as text")
expect(pastes([.fileURL: Data(photos.appendingPathComponent("plain.jpg").absoluteString.utf8), .string: words]),
       "a copied file is pasted as a picture")

exit(failed ? 1 : 0)
