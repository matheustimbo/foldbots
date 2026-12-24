// The web build of the Flutter app (apps/app), served by the real central service, in a headless Chrome.
// Each flow is judged by what the page shows and by what a second app reads from the service.
// `mise run app-central` builds both and runs this.
//
// Flutter draws on a canvas, so the page is read and pressed by its accessibility tree, as a screen reader
// does: real elements, with the roles and the words that the app's own tests hold. No place on the screen is
// written down here, and nothing is in the app for these tests. The presses are the mouse's own.
@Timeout(Duration(minutes: 2))
library;

import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

import '../../../apps/app/tool/chrome.dart';
import 'lab.dart';

const _nino = ChannelId('ch_nino');

/// Finds what a screen reader would name. A text of somebody else stands between marks that keep its
/// direction to itself, and nobody hears those.
const _find = r'''
(role, name) => {
  const plain = (text) => (text ?? '').replace(/[\u2066-\u2069]/g, '').replace(/\s+/g, ' ').trim();
  const roles = { textbox: 'input, textarea', button: '[role=button], button', heading: 'h1, h2, h3, h4, h5, h6' };
  const all = [...document.querySelectorAll(roles[role])].filter((el) => el.closest('flt-semantics-host'));
  const el = all.find((el) => new RegExp(name, 'u').test(plain(el.ariaLabel) || plain(el.textContent)));
  if (!el) return null;
  const at = el.getBoundingClientRect();
  return { x: at.x + at.width / 2, y: at.y + at.height / 2, off: el.ariaDisabled === 'true' };
}
''';

const _says = r'''
[...document.querySelectorAll('flt-semantics-host')]
  .map((host) => host.innerText + [...host.querySelectorAll('[aria-label]')].map((el) => '\n' + el.ariaLabel).join(''))
  .join('\n').replace(/[\u2066-\u2069]/g, '')
''';

/// The app in a browser of its own, as its owner uses it.
final class _Page {
  _Page._(this._tab, this._service);

  static Future<_Page> open(Chrome chrome, Service service) async {
    final page = _Page._(await chrome.tab(width: 1024, height: 1000), service);
    final tab = page._tab;
    final hearing = tab.heard.listen(page._hears);
    addTearDown(hearing.cancel);
    for (final domain in ['Network', 'Log']) {
      await tab.send('$domain.enable');
    }
    await tab.watchFirstFrame();
    return page;
  }

  final Tab _tab;
  final Service _service;

  /// What the browser says went wrong.
  final _errors = <String>[];

  /// Every host that the page asked for anything.
  final hosts = <String>{};

  /// What it got of the page's files: the path and the status, in order.
  final got = <(String, int)>[];

  /// The connection was cut on purpose, and the browser says so.
  bool mayFail = false;

  /// What went wrong, but for what the browser says of an answer that lets nobody in.
  List<String> get errors => [..._errors, ..._tab.errors];

  void _hears(Map<String, Object?> message) {
    final params = message['params']! as Map<String, Object?>;
    switch (message['method']) {
      case 'Log.entryAdded':
        final entry = params['entry']! as Map<String, Object?>;
        final path = Uri.tryParse('${entry['url']}')?.path;
        final refused =
            '${entry['text']}'.contains(' 401 ') && path == '/session';
        final cut = mayFail && '${entry['source']}' == 'network';
        if (entry['level'] == 'error' && !refused && !cut) {
          _errors.add('${entry['text']} (${entry['url']})');
        }
      case 'Network.requestWillBeSent':
        final request = params['request']! as Map<String, Object?>;
        _asked(Uri.parse('${request['url']}'));
      case 'Network.webSocketCreated':
        _asked(Uri.parse('${params['url']}'));
      case 'Network.responseReceived':
        final answer = params['response']! as Map<String, Object?>;
        final status = (answer['status']! as num).toInt();
        got.add((Uri.parse('${answer['url']}').path, status));
    }
  }

  void _asked(Uri address) {
    if (address.hasAuthority) hosts.add(address.authority);
  }

  /// Goes to an address, or loads the page again, until the app draws. Then turns the accessibility tree on,
  /// as a screen reader does.
  Future<void> load([String? address]) async {
    await _tab.evaluate('window.__drawn = false');
    if (address == null) {
      await _tab.send('Page.reload');
    } else {
      await _tab.go(address);
    }
    await _tab.drawn();
    const button = "document.querySelector('flt-semantics-placeholder')";
    await _tab.until('$button !== null');
    await _tab.evaluate('$button.click()');
    await _tab.until("document.querySelector('flt-semantics-host *') !== null");
  }

  Future<void> goTo(String hash) =>
      _tab.evaluate("window.location.hash = '$hash'");

  Future<String> text() async => '${await _tab.evaluate(_says)}';

  /// Until the page says this.
  Future<void> says(Pattern words) => _until(
    () async => (await text()).contains(words),
    () async => 'the page never said "$words". It says:\n${await text()}',
  );

  Future<bool> shows(String role, String name) async =>
      await _at(role, name) != null;

  Future<Map<String, Object?>?> _at(String role, String name) async =>
      await _tab.evaluate('($_find)(${_js(role)}, ${_js(name)})')
          as Map<String, Object?>?;

  /// Presses a button with the mouse until [done]. One that comes on screen takes no press in its first
  /// second, and one that moved does not either, so it is pressed again.
  Future<void> press(String name, Future<bool> Function() done) => _until(
    () async {
      if (await done()) return true;
      final at = await _at('button', name);
      if (at == null || at['off'] == true) return false;
      await _click(at);
      final waited = Stopwatch()..start();
      while (waited.elapsedMilliseconds < 1200) {
        if (await done()) return true;
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      return false;
    },
    () async => 'pressing "$name" did not do it. It says:\n${await text()}',
  );

  /// Writes in a field, in the place of what stood there, as the owner who selects it all.
  Future<void> write(String field, String words) => _until(() async {
    final at = await _at('textbox', field);
    if (at == null) return false;
    await _click(at);
    // The app takes the field over once it heard of the press.
    await Future<void>.delayed(const Duration(milliseconds: 300));
    await _tab.evaluate('document.activeElement.select?.()');
    await _tab.send('Input.insertText', {'text': words});
    await Future<void>.delayed(const Duration(milliseconds: 100));
    return await _tab.evaluate('document.activeElement.value') == words;
  }, () async => 'the field "$field" took no text. It says:\n${await text()}');

  Future<void> enter() async {
    for (final type in ['keyDown', 'keyUp']) {
      await _tab.send('Input.dispatchKeyEvent', {
        'type': type,
        'key': 'Enter',
        'code': 'Enter',
        'windowsVirtualKeyCode': 13,
        if (type == 'keyDown') 'text': '\r',
      });
    }
  }

  Future<void> _click(Map<String, Object?> at) async {
    for (final type in ['mouseMoved', 'mousePressed', 'mouseReleased']) {
      await _tab.send('Input.dispatchMouseEvent', {
        'type': type,
        'x': at['x'],
        'y': at['y'],
        if (type != 'mouseMoved') ...{'button': 'left', 'clickCount': 1},
      });
    }
  }

  Future<void> _until(
    Future<bool> Function() check,
    Future<String> Function() otherwise,
  ) async {
    final waited = Stopwatch()..start();
    while (!await check()) {
      if (waited.elapsed > const Duration(seconds: 30)) {
        fail('${await otherwise()}\n${errors.join('\n')}');
      }
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
  }

  /// Nothing went wrong, and nobody but the service was asked for anything.
  void isClean() {
    expect(errors, isEmpty);
    expect(hosts, {'127.0.0.1:${_service.wire.port}'});
  }
}

String _js(String text) => "'${text.replaceAll(r'\', r'\\')}'";

/// A copy of the build that is this flow's own, closed to the writes of others.
Future<Directory> _build(String name) async {
  final from = Platform.environment['FOLDBOTS_WEB_BUILD'];
  if (from == null) {
    throw StateError(
      'FOLDBOTS_WEB_BUILD is not set. Run: mise run app-central',
    );
  }
  final to = '${Platform.environment['FOLDBOTS_LAB']}/$name-web';
  for (final [program, ...words] in [
    ['cp', '-R', from, to],
    ['chmod', '-R', 'u+rwX,go-w', to],
  ]) {
    final ran = await Process.run(program, words);
    expect(ran.exitCode, 0, reason: '${ran.stderr}');
  }
  return Directory(to);
}

void main() {
  late final Chrome chrome;
  setUpAll(() async => chrome = await Chrome.open());
  tearDownAll(() => chrome.close());

  test('a device is let in, reads, writes, approves, stays in, and is out '
      'once another removed it', () async {
    final web = await _build('whole');
    final service = await Service.start('whole', web: web.path);
    final other = await App.paired(service, name: 'Outro');
    await other.show(_nino);
    final page = await _Page.open(chrome, service);

    // By a link that works once.
    final link = await service.link();
    await page.load(link);
    await page.write(r'^Nome deste aparelho$', 'Navegador');
    await page.press(
      r'^(Entrar|Abrir o FoldBots)$',
      () => page.shows('button', '^Release Bento'),
    );
    expect(await page.text(), contains('Lume'));
    await until(
      () => expect(other.state.devices!.map((d) => d.name), [
        'Outro',
        'Navegador',
      ]),
    );

    // A conversation.
    const field = r'^Mensagem para Nino$';
    await page.press(r'^Nino', () => page.shows('textbox', field));
    await page.write(field, 'Olá, uma vez');
    await page.enter();
    const answer =
        'You said: Olá, uma vez. I am a bot of the lab, and this is all I do.';
    await page.says(answer);
    await until(() => expect(other.texts(_nino), ['Olá, uma vez', answer]));

    // A request of the bot. It is read whole, and approved by this page.
    await page.write(field, 'ask');
    await page.enter();
    await until(() => expect(other.state.requests, hasLength(1)));
    // It came while the owner was writing, so it is closed.
    await page.press(
      r'Posso rodar este comando\?.*Abrir$',
      () => page.shows('button', r'^Aprovar$'),
    );
    await page.press(
      r'^Aprovar$',
      () async => (await page.text()).contains('You said yes, once.'),
    );
    await until(() => expect(other.state.requests, isEmpty));

    // The same device after the page loaded again, with nothing sent twice over the network.
    final device = other.state.devices!.last.clientId;
    page.got.clear();
    await page.load();
    await page.says('You said yes, once.');
    expect(other.state.devices!.last.clientId, device);
    final engine = page.got.where((file) => file.$1.endsWith('.wasm'));
    expect(engine, isNotEmpty);
    page.isClean();

    // Another device removes it.
    other.client.removeDevice(device);
    await page.says('Este aparelho foi removido.');
    await page.load();
    await page.says('Este aparelho foi removido.');
    expect(await page.shows('button', '^Release Bento'), isFalse);
    page.isClean();
  });

  test('a page that was open when a newer version came runs no part of it, and '
      'is whole again once it loads', () async {
    final web = await _build('newer');
    final service = await Service.start('newer', web: web.path);
    final page = await _Page.open(chrome, service);
    await page.load(await service.link());
    await page.press(
      r'^(Entrar|Abrir o FoldBots)$',
      () => page.shows('button', '^Release Bento'),
    );
    page.isClean();

    // The same names, and in each of the parts another program: the same one with a note at its end.
    page.mayFail = true;
    await service.end(ProcessSignal.sigterm);
    final bootstrap = File('${web.path}/flutter_bootstrap.js');
    var starts = await bootstrap.readAsString();
    final parts = web.listSync().whereType<File>().where(
      (file) => RegExp(r'/main\.dart_module\d+\.wasm$').hasMatch(file.path),
    );
    expect(parts, isNotEmpty);
    for (final part in parts) {
      final bytes = part.readAsBytesSync();
      final newer = [...bytes, 0, 2, 1, 0x6e];
      part.writeAsBytesSync(newer);
      final was = '${sha256.convert(bytes)}';
      expect(starts, contains(was));
      starts = starts.replaceAll(was, '${sha256.convert(newer)}');
    }
    await bootstrap.writeAsString(starts);
    await service.run();

    page.got.clear();
    await page.goTo('#/ajustes/aparelhos');
    // It got the part of the newer version, and asked for it again, as for one that did not come.
    bool isPart((String, int) file) =>
        file.$1.contains('_module') && file.$2 == 200;
    await until(() {
      final parts = page.got.where(isPart).map((file) => file.$1).toList();
      expect(parts.toSet().length, lessThan(parts.length));
    });
    await page.says('Sem conexão. Tentando de novo…');
    expect(await page.text(), isNot(contains('Adicionar aparelho')));

    page.mayFail = false;
    await page.load();
    await page.says('Adicionar aparelho');
    page.isClean();
  });
}
