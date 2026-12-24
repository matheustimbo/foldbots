import 'dart:convert';
import 'dart:io';

import 'package:app/text/address.dart';
import 'package:flutter_test/flutter_test.dart';

/// What a browser takes for an address, and this app leaves as characters. A link that is not there misleads nobody.
bool _isLeftOut(String text) =>
    !RegExp(r'^https?://(?!\.(?:[:/]|$))[^/]', caseSensitive: false).hasMatch(text) ||
    text.length > 2048 ||
    text.contains(RegExp('[\t@%[\u202E\u200B]')) && text.contains(RegExp('//[^/]*[\t@%[\u202E\u200B]')) ||
    text.contains('\t');

void main() {
  final cases = [
    for (final each in jsonDecode(File('test/text/addresses.json').readAsStringSync()) as List<Object?>)
      ((each! as List<Object?>)[0]! as String, (each as List<Object?>)[1] as String?),
  ];

  test('an address is where a browser goes for it, or none', () {
    expect(cases.length, greaterThan(400));
    final wrong = [
      for (final (text, browser) in cases)
        if (webAddress(text) case final here when here != browser && !(here == null && _isLeftOut(text)))
          '${jsonEncode(text)}: $here, and a browser goes to $browser',
    ];
    expect(wrong, isEmpty);
  });

  test('every address it gives is in ASCII and reads as itself', () {
    for (final (text, _) in cases) {
      final address = webAddress(text);
      if (address == null) continue;
      expect(address, matches(RegExp(r'^[!-~]+$')));
      expect(webAddress(address), address, reason: text);
    }
  });
}
