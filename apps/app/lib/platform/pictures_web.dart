import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:math';
import 'dart:typed_data';

import 'package:foldbots_client/foldbots_client.dart' show uploadBytesMax;
import 'package:web/web.dart' as web;

import 'picture_header.dart';

/// Tells [reads] once the owner chose. Not every browser says that they chose none: then this never ends.
Future<List<Uint8List>> choose(int left, List<String> labels, void Function() reads) async {
  final input = web.HTMLInputElement()
    ..type = 'file'
    ..multiple = left > 1
    ..accept = 'image/jpeg,image/png,image/gif,image/webp';
  final result = Completer<List<Uint8List>>();
  input.addEventListener(
    'change',
    ((web.Event _) {
      reads();
      result.complete(_read(_files(input.files)));
    }).toJS,
  );
  input.addEventListener(
    'cancel',
    ((web.Event _) {
      result.complete([]);
    }).toJS,
  );
  input.click();
  return result.future;
}

/// A file that lies elsewhere may never come.
const _readWithin = Duration(minutes: 2);

Future<List<Uint8List>> _read(List<web.File> files) async {
  if (files.length > 8) throw const FormatException();
  Future<List<Uint8List>> all() async => [for (final file in files) await preparePicture(file)];
  return all().timeout(_readWithin);
}

Future<Uint8List> preparePicture(web.File file) async {
  if (file.size > 10 << 20) throw const FormatException();
  final bytes = (await file.arrayBuffer().toDart).toDart.asUint8List();
  if (!fitsPicture(bytes)) throw const FormatException();
  // Drawing the first frame onto a new canvas discards EXIF, GPS and the name.
  final bitmap = await web.window.createImageBitmap(file).toDart;
  try {
    final canvas = web.HTMLCanvasElement();
    for (final longest in [2048, 1600, 1200, 900, 640, 440]) {
      final scale = min(1.0, longest / max(bitmap.width, bitmap.height));
      canvas.width = max(1, (bitmap.width * scale).round());
      canvas.height = max(1, (bitmap.height * scale).round());
      final ctx = canvas.getContext('2d')! as web.CanvasRenderingContext2D;
      ctx.fillStyle = '#fff'.toJS;
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      final jpeg = canvas.toDataURL('image/jpeg', 0.84.toJS);
      if (!jpeg.startsWith('data:image/jpeg;base64,')) throw const FormatException();
      final result = base64Decode(jpeg.split(',').last);
      if (result.length <= uploadBytesMax) return result;
    }
    throw const FormatException();
  } finally {
    bitmap.close();
  }
}

void Function() listen(void Function(Future<List<Uint8List>> Function()) receive, bool Function() focused) {
  final paste = ((web.ClipboardEvent event) {
    if (!focused()) return;
    final files = _files(event.clipboardData?.files);
    if (files.isEmpty) return;
    event.preventDefault();
    receive(() => _read(files));
  }).toJS;
  final over = ((web.DragEvent e) {
    if (e.dataTransfer?.types.toDart.any((v) => v.toDart == 'Files') ?? false) {
      e.preventDefault();
    }
  }).toJS;
  final drop = ((web.DragEvent event) {
    final files = _files(event.dataTransfer?.files);
    if (files.isEmpty) return;
    event.preventDefault();
    receive(() => _read(files));
  }).toJS;
  web.document.addEventListener('paste', paste);
  web.document.addEventListener('dragover', over);
  web.document.addEventListener('drop', drop);
  return () {
    web.document.removeEventListener('paste', paste);
    web.document.removeEventListener('dragover', over);
    web.document.removeEventListener('drop', drop);
  };
}

List<web.File> _files(web.FileList? list) => [
  if (list != null)
    for (var i = 0; i < min(9, list.length); i++) list.item(i)!,
];
