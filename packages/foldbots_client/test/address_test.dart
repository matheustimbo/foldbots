// The port of apps/web/src/core/address.test.ts, and the pairing link as an app reads it.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

final _page = Uri.parse('https://bots.example/app/index.html?x=1#/c/1');
String? _of(Iterable<String?> configured, [Uri? page]) =>
    serviceAddress(configured, page ?? _page)?.toString();

void main() {
  group("the service's address", () {
    test('is the first one that says something', () {
      expect(
        _of(['wss://a.example/s', 'wss://b.example/s']),
        'wss://a.example/s',
      );
      expect(_of([null, '', '  ', ' wss://b.example/s ']), 'wss://b.example/s');
    });

    test('is none when nothing says it: the app never guesses one', () {
      expect(_of([]), isNull);
      expect(_of([null, '  ']), isNull);
    });

    test("takes a path on the page's own host, with the page's security", () {
      expect(_of(['/service']), 'wss://bots.example/service');
      expect(
        _of(['/service'], Uri.parse('http://127.0.0.1:8080/')),
        'ws://127.0.0.1:8080/service',
      );
    });

    test('turns http into ws, and drops a fragment, which a socket '
        'refuses', () {
      expect(_of(['https://a.example/s#part']), 'wss://a.example/s');
      expect(_of(['http://a.example/s']), 'ws://a.example/s');
    });

    test('is none for what no socket opens', () {
      for (final bad in [
        'ftp://a.example/',
        'javascript:alert(1)',
        'wss://',
        'http://[',
      ]) {
        expect(_of([bad]), isNull, reason: bad);
      }
    });
  });

  group('a pairing link', () {
    final code = 'C' * 22;
    const home = 'https://machine.example-tailnet.ts.net';

    test('says the service and the code, and prints neither the code', () {
      final read = readPairingLink(' $home/pair#$code\n')!;
      expect('${read.service}', home);
      expect(read.link.code, code);
      expect('$read', isNot(contains(code)));
    });

    test('goes without encryption only to this computer itself', () {
      for (final own in ['127.0.0.1:4100', 'localhost:4100', '[::1]:4100']) {
        expect(readPairingLink('http://$own/pair#$code'), isNotNull);
      }
      for (final other in [
        'http://machine.example-tailnet.ts.net/pair#$code',
        'http://127.0.0.1.example/pair#$code',
        'http://localhost.example/pair#$code',
      ]) {
        expect(readPairingLink(other), isNull, reason: other);
      }
    });

    test('is nothing else', () {
      for (final text in [
        '',
        code,
        home,
        '$home/pair',
        '$home/pair#',
        '$home/#$code',
        '$home/other#$code',
        'https://someone@machine.example-tailnet.ts.net/pair#$code',
        'https://machine.example-tailnet.ts.net:x/pair#$code',
        'javascript:alert(1)//pair#$code',
      ]) {
        expect(readPairingLink(text), isNull, reason: text);
      }
    });
  });
}
