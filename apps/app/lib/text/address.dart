import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart' show isOwnName;

/// The longest address that is a link.
const _addressMax = 2048;
final _scheme = RegExp('^(https?)://', caseSensitive: false);

/// The address a browser goes to for what was written, in ASCII, or null when that is no page of the web.
///
/// It is what is shown to the owner and what is opened, so it reads [raw] as the URL standard does and not as
/// `Uri.parse`, which keeps `HTTP://127.1` and a letter of another alphabet as they are. Where the two could differ, it
/// is no link: a host with a `%` in it, one with a name before it, as in `https://bank.example@other.example`, which is
/// there to be misread, and one in IPv6.
String? webAddress(String raw) {
  final scheme = _scheme.firstMatch(raw);
  if (scheme == null || raw.length > _addressMax) return null;
  // A browser leaves these out, wherever they are.
  if (raw.contains(RegExp('[\t\n\r]'))) return null;
  final rest = raw.substring(scheme.end);
  final hostEnd = rest.indexOf(RegExp(r'[/\\?#]'));
  final authority = hostEnd < 0 ? rest : rest.substring(0, hostEnd);
  final after = hostEnd < 0 ? '' : rest.substring(hostEnd);
  final parts = RegExp(r'^([^:@%\[\]]+)(?::([0-9]*))?$').firstMatch(authority);
  final host = parts == null ? null : _host(parts[1]!);
  if (host == null) return null;
  final secure = scheme[1]!.toLowerCase() == 'https';
  final said = parts![2] ?? '';
  final port = said.isEmpty ? null : int.tryParse(said);
  if (said.isNotEmpty && (port == null || port > 65535)) return null;
  final shown = port == null || port == (secure ? 443 : 80) ? '' : ':$port';
  return '${secure ? 'https' : 'http'}://$host$shown${_path(after)}';
}

/// The host of an address, without the point that may be at its end.
String hostOf(String address) => (Uri.tryParse(address)?.host ?? '').replaceFirst(RegExp(r'\.$'), '');

/// Whether an address, as [webAddress] gives it, is of this device or of the service at [home], at any port: the app is
/// not the bot's to steer.
bool leadsHome(String to, String home) {
  final host = hostOf(to);
  return host.isEmpty || host == home || host == hostOf('${Uri.base}') || host == '0.0.0.0' || isOwnName(host);
}

String _path(String after) {
  final hash = after.indexOf('#');
  final fragment = hash < 0 ? '' : '#${_encoded(after.substring(hash + 1), _inFragment)}';
  final before = hash < 0 ? after : after.substring(0, hash);
  final ask = before.indexOf('?');
  final query = ask < 0 ? '' : '?${_encoded(before.substring(ask + 1), _inQuery)}';
  final path = (ask < 0 ? before : before.substring(0, ask)).replaceAll(r'\', '/');
  final steps = <String>[];
  final written = path.isEmpty ? const <String>[''] : path.substring(1).split('/');
  for (final (i, step) in written.indexed) {
    final isLast = i == written.length - 1;
    final plain = step.replaceAll(RegExp('%2e', caseSensitive: false), '.');
    if (plain == '..') {
      if (steps.isNotEmpty) steps.removeLast();
      if (isLast) steps.add('');
    } else if (plain == '.') {
      if (isLast) steps.add('');
    } else {
      steps.add(_encoded(step, _inPath));
    }
  }
  return '/${steps.join('/')}$query$fragment';
}

const _inFragment = ' "<>`';
const _inQuery = ' "#<>\'';
const _inPath = ' "#<>?^`{}';

String _encoded(String text, String also) {
  final out = StringBuffer();
  for (final byte in utf8.encode(text)) {
    final c = String.fromCharCode(byte);
    out.write(
      byte < 0x21 || byte > 0x7e || also.contains(c) ? '%${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}' : c,
    );
  }
  return out.toString();
}

/// The points of other scripts, which a browser takes for one.
final _points = RegExp('[\u3002\uFF0E\uFF61]');
final _forbidden = RegExp(
  r'[\x00-\x20"#$%&'
  "'"
  r'()*+,/:;<=>?@\[\\\]^`{|}~\x7f]',
);
final _letters = RegExp(r'^[\p{L}\p{M}\p{N}\-_]+$', unicode: true);
final _ascii = RegExp(r'^[\x00-\x7f]*$');

String? _host(String written) {
  final host = written.replaceAll(_points, '.').toLowerCase();
  if (_forbidden.hasMatch(host)) return null;
  final labels = <String>[];
  for (final label in host.split('.')) {
    if (_ascii.hasMatch(label)) {
      labels.add(label);
    } else {
      if (!_letters.hasMatch(label)) return null;
      labels.add('xn--${_punycode(label.runes.toList())}');
    }
  }
  if (labels.every((label) => label.isEmpty)) return null;
  // One empty label is the point at the very end.
  final last = labels.last.isEmpty && labels.length > 1 ? labels[labels.length - 2] : labels.last;
  if (RegExp(r'^(?:[0-9]+|0x[0-9a-f]*)$').hasMatch(last)) return _numbers(labels);
  return labels.join('.');
}

/// A host in numbers, such as `127.1` or `2130706433`, as the four that it stands for.
String? _numbers(List<String> labels) {
  final parts = labels.last.isEmpty ? labels.sublist(0, labels.length - 1) : labels;
  if (parts.length > 4) return null;
  final numbers = <int>[];
  for (final part in parts) {
    final number = switch (part) {
      '' => null,
      '0x' => 0,
      _ when part.startsWith('0x') => int.tryParse(part.substring(2), radix: 16),
      _ when part.length > 1 && part.startsWith('0') => int.tryParse(part.substring(1), radix: 8),
      _ => int.tryParse(part),
    };
    if (number == null || number < 0) return null;
    numbers.add(number);
  }
  final last = numbers.removeLast();
  var room = 1;
  for (var i = numbers.length; i < 4; i++) {
    room *= 256;
  }
  if (numbers.any((number) => number > 255) || last >= room) return null;
  final bytes = [...numbers];
  for (var left = 4 - numbers.length; left > 0; left--) {
    room ~/= 256;
    bytes.add(last ~/ room % 256);
  }
  return bytes.join('.');
}

/// A label of a host in ASCII (RFC 3492).
String _punycode(List<int> label) {
  final out = StringBuffer(String.fromCharCodes(label.where((c) => c < 0x80)));
  final plain = out.length;
  if (plain > 0) out.write('-');
  var (n, delta, bias, done) = (0x80, 0, 72, plain);
  while (done < label.length) {
    final next = label.where((c) => c >= n).reduce((a, b) => a < b ? a : b);
    delta += (next - n) * (done + 1);
    n = next;
    for (final c in label) {
      if (c < n) delta++;
      if (c != n) continue;
      var q = delta;
      for (var k = 36; ; k += 36) {
        final t = k <= bias ? 1 : (k >= bias + 26 ? 26 : k - bias);
        if (q < t) break;
        out.writeCharCode(_digit(t + (q - t) % (36 - t)));
        q = (q - t) ~/ (36 - t);
      }
      out.writeCharCode(_digit(q));
      var left = done == plain ? delta ~/ 700 : delta ~/ 2;
      left += left ~/ (done + 1);
      var k = 0;
      for (; left > 455; k += 36) {
        left ~/= 35;
      }
      bias = k + 36 * left ~/ (left + 38);
      delta = 0;
      done++;
    }
    delta++;
    n++;
  }
  return out.toString();
}

int _digit(int d) => d < 26 ? 0x61 + d : 0x30 + d - 26;
