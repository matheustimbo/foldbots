// The web build of the Flutter app (apps/app), served by the real central service, in a headless Chrome.
// Each flow is judged by what the page shows and by what a second app reads from the service.
// `mise run app-central` builds both and runs this.
//
// Flutter draws on a canvas, so the page is read and pressed by its accessibility tree, as a screen reader
// does: real elements, with the roles and the words that the app's own tests hold. No place on the screen is
// written down here, and nothing is in the app for these tests. The presses are the mouse's own.
@Timeout(Duration(minutes: 2))
library;

import 'dart:async';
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

  static Future<_Page> open(Service service) async {
    // A browser of its own: one that has the pages of other flows open may hide this one, and draws nothing of
    // a page that is hidden.
    // Without WebGL, Flutter gives a browser the JavaScript build. Chromium draws it by itself where it has no
    // graphics card to use.
    final chrome = await Chrome.open(flags: ['--enable-unsafe-swiftshader']);
    addTearDown(chrome.close);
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

  /// What came over the network for each request: the path, the status and the `Content-Encoding`. A file that
  /// the browser had, and asked for again, is a 304 here and a 200 in [got].
  List<(String, int, String?)> get came => [
    for (final (request, status, encoding) in _came)
      (_paths[request] ?? '', status, encoding),
  ];

  /// By the request's id: the browser may tell what came before it tells of the request.
  final _came = <(String, int, String?)>[];
  final _paths = <String, String>{};

  /// How often a page was loaded here, by this test or by itself.
  int loads = 0;

  /// The tag that the parts that load late get in the place of the service's, as from a proxy.
  String? _tag;

  /// The connection was cut on purpose, and the browser says so.
  bool mayFail = false;

  /// The device is being removed. A page that was still opening its socket is then refused there too: it shows
  /// what it kept before it is connected.
  bool isRemoved = false;

  /// What went wrong, but for what the browser says of an answer that lets nobody in.
  List<String> get errors => [..._errors, ..._tab.errors];

  void _hears(Map<String, Object?> message) {
    final params = message['params']! as Map<String, Object?>;
    switch (message['method']) {
      case 'Log.entryAdded':
        final entry = params['entry']! as Map<String, Object?>;
        final path = Uri.tryParse('${entry['url']}')?.path;
        final refused =
            '${entry['text']}'.contains(' 401 ') && path == '/session' ||
            isRemoved &&
                '${entry['text']}'.startsWith('WebSocket connection to ') &&
                '${entry['text']}'.contains("/service' failed: HTTP Auth");
        final cut = mayFail && '${entry['source']}' == 'network';
        if (entry['level'] == 'error' && !refused && !cut) {
          _errors.add('${entry['text']} (${entry['url']})');
        }
      case 'Page.frameNavigated':
        final frame = params['frame']! as Map<String, Object?>;
        if (frame['parentId'] == null) loads++;
      case 'Network.requestWillBeSent':
        final request = params['request']! as Map<String, Object?>;
        final address = Uri.parse('${request['url']}');
        _paths['${params['requestId']}'] = address.path;
        _asked(address);
      case 'Network.responseReceivedExtraInfo':
        final headers = params['headers']! as Map<String, Object?>;
        final encoding = headers.entries
            .where((header) => header.key.toLowerCase() == 'content-encoding')
            .firstOrNull;
        _came.add((
          '${params['requestId']}',
          (params['statusCode']! as num).toInt(),
          encoding?.value as String?,
        ));
      case 'Fetch.requestPaused':
        final headers = (params['responseHeaders']! as List<Object?>)
            .cast<Map<String, Object?>>();
        unawaited(
          _tab.send('Fetch.continueResponse', {
            'requestId': params['requestId'],
            'responseCode': params['responseStatusCode'],
            'responseHeaders': [
              for (final header in headers)
                if ('${header['name']}'.toLowerCase() != 'etag') header,
              {'name': 'etag', 'value': _tag},
            ],
          }),
        );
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

  /// Goes to an address, or loads the page again, until the app draws and can be read.
  Future<void> load([String? address]) async {
    await _tab.evaluate('window.__drawn = false');
    if (address == null) {
      await _tab.send('Page.reload');
    } else {
      await _tab.go(address);
    }
    await opensAgain();
  }

  /// The page loads itself again, with no press and nothing asked of the browser here. Until then it never says
  /// [not].
  Future<void> loadsItself({required String not}) async {
    final before = loads;
    await _until(() async {
      if (loads > before) return true;
      try {
        final said = await text();
        // Read of the page of before only if that one is still there.
        if (loads == before) expect(said, isNot(contains(not)));
      } on StateError {
        // The page went while it was read.
      }
      return false;
    }, () async => 'the page never loaded itself. It says:\n${await text()}');
    await opensAgain();
  }

  /// Waits until the app of the page that came draws, and turns the accessibility tree on, as a screen reader does.
  /// Each page begins without it, also one that loaded itself.
  Future<void> opensAgain() async {
    await _tab.drawn();
    const button = "document.querySelector('flt-semantics-placeholder')";
    await _tab.until('$button !== null');
    await _tab.evaluate('$button.click()');
    await _tab.until("document.querySelector('flt-semantics-host *') !== null");
  }

  /// Every page from here on takes this browser for Safari, by the one word that Flutter's loader looks at.
  Future<void> isSafari() =>
      _tab.send('Page.addScriptToEvaluateOnNewDocument', {
        'source': "Object.defineProperty(Navigator.prototype, 'vendor', { get: () => 'Apple Computer, Inc.' });",
      });

  /// Has every part that loads late come with this tag.
  Future<void> tagsParts(String tag) {
    _tag = tag;
    return _tab.send('Fetch.enable', {
      'patterns': [
        {'urlPattern': '*/main.dart_module*', 'requestStage': 'Response'},
      ],
    });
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

  /// Until the field has these words, once the owner is in it.
  Future<void> holds(String field, String words) => _until(() async {
    final at = await _at('textbox', field);
    if (at == null) return false;
    await _click(at);
    await Future<void>.delayed(const Duration(milliseconds: 300));
    return await _tab.evaluate('document.activeElement.value') == words;
  }, () async => 'the field "$field" does not have "$words"');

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

/// A copy of the build that is this flow's own, closed to the writes of others. [of] says which build.
Future<Directory> _build(
  String name, {
  String of = 'FOLDBOTS_WEB_BUILD',
}) async {
  final from = Platform.environment[of];
  if (from == null) {
    throw StateError('$of is not set. Run: mise run app-central');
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
  test('a device is let in, reads, writes, approves, stays in, and is out '
      'once another removed it', () async {
    final web = await _build('whole');
    final service = await Service.start('whole', web: web.path);
    final other = await App.paired(service, name: 'Outro');
    await other.show(_nino);
    final page = await _Page.open(service);

    // By a link that works once.
    final link = await service.link();
    await page.load(link);
    await page.write(r'^Nome deste aparelho$', 'Navegador');
    await page.press(
      r'^(Entrar|Abrir o FoldBots)$',
      () => page.shows('button', '^Release Bento'),
    );
    expect(await page.text(), contains('Lume'));
    // The service knew the compressed forms of the build for what they are.
    expect(page.came, contains(('/main.dart.wasm', 200, 'br')));
    expect(page.came, contains(('/main.dart.mjs', 200, 'br')));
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

    // The same device after the page loaded again, with no file sent twice over the network.
    final device = other.state.devices!.last.clientId;
    page._came.clear();
    await page.load();
    await page.says('You said yes, once.');
    expect(other.state.devices!.last.clientId, device);
    final files = {
      for (final (path, status, _) in page.came)
        if (path != '/' && File('${web.path}$path').existsSync()) path: status,
    };
    expect(
      files.keys,
      containsAll(['/main.dart.wasm', '/canvaskit/skwasm.wasm']),
    );
    expect(files.values.toSet(), {304}, reason: '$files');
    page.isClean();

    // Another device removes it.
    page.isRemoved = true;
    other.client.removeDevice(device);
    await page.says('Este aparelho foi removido.');
    await page.load();
    await page.says('Este aparelho foi removido.');
    expect(await page.shows('button', '^Release Bento'), isFalse);
    page.isClean();
  });

  // Flutter gives its WebAssembly build to Chromium alone. Safari and Firefox get the other one, with an engine that
  // no other flow here loads.
  test('a browser that gets the JavaScript build is let in, sends a message and stays in', () async {
    final web = await _build('javascript');
    final service = await Service.start('javascript', web: web.path);
    final other = await App.paired(service, name: 'Outro');
    await other.show(_nino);
    final page = await _Page.open(service);
    await page.isSafari();
    void tookJavaScript() {
      final paths = page.got.map((file) => file.$1).toSet();
      expect(
        paths,
        containsAll(['/main.dart.js', '/canvaskit/canvaskit.wasm']),
      );
      expect(
        paths.where((path) => path.contains(RegExp('main.dart.wasm|skwasm'))),
        isEmpty,
      );
    }

    await page.load(await service.link());
    await page.press(
      r'^(Entrar|Abrir o FoldBots)$',
      () => page.shows('button', '^Release Bento'),
    );
    tookJavaScript();
    const field = r'^Mensagem para Nino$';
    await page.press(r'^Nino', () => page.shows('textbox', field));
    await page.write(field, 'Olá, do iPad');
    await page.enter();
    const answer =
        'You said: Olá, do iPad. I am a bot of the lab, and this is all I do.';
    await page.says(answer);
    await until(() => expect(other.texts(_nino), ['Olá, do iPad', answer]));

    final device = other.state.devices!.last.clientId;
    page.got.clear();
    await page.load();
    await page.says(answer);
    tookJavaScript();
    expect(other.state.devices!.last.clientId, device);
    page.isClean();
  });

  test(
    'a part that loads late comes by a proxy with tags of its own',
    () async {
      final web = await _build('tags');
      final service = await Service.start('tags', web: web.path);
      final page = await _Page.open(service);
      await page.tagsParts('"6767f1c2-9c40"');
      await page.load(await service.link());
      await page.press(
        r'^(Entrar|Abrir o FoldBots)$',
        () => page.shows('button', '^Release Bento'),
      );
      await page.goTo('#/ajustes/aparelhos');
      await page.says('Adicionar aparelho');
      page.isClean();
    },
  );

  test('letters that the fonts of the app do not have come from the service, '
      'the emoji first', () async {
    final web = await _build('letters');
    final service = await Service.start('letters', web: web.path);
    final other = await App.paired(service, name: 'Outro');
    await other.show(_nino);
    final page = await _Page.open(service);
    await page.load(await service.link());
    const field = r'^Mensagem para Nino$';
    await page.press(
      r'^(Entrar|Abrir o FoldBots)$',
      () => page.shows('button', '^Release Bento'),
    );
    await page.press(r'^Nino', () => page.shows('textbox', field));
    page.got.clear();
    await page.write(field, 'Pronto 🎉 ✅ ★, שלום, 日本語');
    await page.enter();
    await until(() => expect(other.texts(_nino), hasLength(2)));
    // The engine asks for what it lacks, and says so when nobody has it.
    List<(String, int)> fonts() => [
      for (final file in page.got)
        if (file.$1.startsWith('/fallback-fonts/')) file,
    ];
    await until(() {
      for (final family in ['notocoloremoji', 'notosanshebrew']) {
        expect(fonts().map((font) => font.$1), anyElement(contains(family)));
      }
      expect(
        fonts().map((font) => font.$1),
        anyElement(contains(RegExp('notosans(jp|sc|tc|hk|kr)/'))),
      );
    });
    expect(
      fonts().map((font) => font.$2).toSet().difference({200, 304}),
      isEmpty,
    );
    page.isClean();
  });

  // The page of the owner's test was the React app until the end of 2026. A browser that is in stays in when the
  // page becomes this app, and also when `first-bot.sh back` brings the other one again.
  test('a browser that came in by the React page is in this one, with what it kept, '
      'and nothing unsent is lost on the way', () async {
    final web = await _build('react', of: 'FOLDBOTS_REACT_BUILD');
    final service = await Service.start('react', web: web.path, updates: true);
    final other = await App.paired(service, name: 'Outro');
    await other.show(_nino);
    final page = await _Page.open(service);
    final tab = page._tab;

    /// Does something with an element of the React page, which has them all in the document.
    Future<void> react(String find, String act) =>
        tab.until('((el) => el ? (($act)(el), true) : false)($find)');
    const type =
        "(text) => (el) => { Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, text); "
        "el.dispatchEvent(new Event('input', { bubbles: true })); }";
    String button(String name) =>
        "[...document.querySelectorAll('button')].find((el) => el.textContent.trim() === ${_js(name)})";
    const app = "document.querySelector('.app') !== null";
    const field = "document.querySelector('textarea')";

    await tab.go(await service.link());
    await react(button('Entrar'), '(el) => el.click()');
    await tab.until(app);
    await until(() => expect(other.state.devices, hasLength(2)));
    final device = other.state.devices!.last.clientId;
    await page.goTo('#/c/$_nino');
    await react(field, "($type)('Escrito na página de antes')");

    /// The service comes back as another version, with this page.
    Future<void> becomes(Directory next, String commit) async {
      page.mayFail = true;
      await service.end(ProcessSignal.sigterm);
      for (final [program, ...words] in [
        ['rm', '-r', web.path],
        ['cp', '-R', next.path, web.path],
      ]) {
        final ran = await Process.run(program, words);
        expect(ran.exitCode, 0, reason: '${ran.stderr}');
      }
      await service.updater.says({
        'running_commit': commit,
        'running_made': Updater.now,
      });
      await service.run();
    }

    final before = await _build('react-before', of: 'FOLDBOTS_REACT_BUILD');
    await becomes(await _build('react-next'), Updater.offered);

    // The page that is open waits for the text, and then gives its place by itself.
    await tab.until("document.body.innerText.includes('Envie ou copie')");
    await react(
      field,
      "(el) => el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }))",
    );
    await until(
      () => expect(other.texts(_nino).first, 'Escrito na página de antes'),
    );
    await page.opensAgain();
    await page.says('Escrito na página de antes');
    expect(other.state.devices!.map((d) => d.clientId), contains(device));
    expect(other.state.devices, hasLength(2));
    const own = r'^Mensagem para Nino$';
    await page.write(own, 'Da página nova');
    await page.enter();
    await until(() => expect(other.texts(_nino), contains('Da página nova')));

    // And back, which waits for a text too.
    await page.write(own, 'Escrito antes de voltar');
    await becomes(before, Updater.runs);
    await page.says('Envie ou copie o que você escreveu');
    await page.holds(own, 'Escrito antes de voltar');
    await page.enter();
    await until(
      () => expect(other.texts(_nino), contains('Escrito antes de voltar')),
    );
    await tab.until(app);
    await tab.until("document.body.innerText.includes('Da página nova')");
    expect(other.state.devices, hasLength(2));
    expect(page.hosts, {'127.0.0.1:${service.wire.port}'});
  });

  group('a page that was open when a newer version came', () {
    const updated = 'O FoldBots foi atualizado';
    const arrived = 'Pronto. O FoldBots está na versão';

    /// A page that is in, of a service that would say so if FoldBots was updated.
    Future<(Service, _Page, Directory)> opened(String name) async {
      final web = await _build(name);
      final service = await Service.start(name, web: web.path, updates: true);
      final page = await _Page.open(service);
      await page.load(await service.link());
      await page.press(
        r'^(Entrar|Abrir o FoldBots)$',
        () => page.shows('button', '^Release Bento'),
      );
      page.isClean();
      return (service, page, web);
    }

    /// The service comes back with a newer build: the same names, and in each of the parts another program, the
    /// same one with a note at its end. It does not say that another version runs.
    Future<void> changes(Service service, _Page page, Directory web) async {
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
    }

    /// The page wants a part. It got the one of the newer version, and asked for it again, as for one that did
    /// not come.
    Future<void> refusesPart(_Page page) async {
      final loads = page.loads;
      page.got.clear();
      await page.goTo('#/ajustes/aparelhos');
      bool isPart((String, int) file) =>
          file.$1.contains('_module') && file.$2 == 200;
      await until(() {
        final parts = page.got.where(isPart).map((file) => file.$1).toList();
        expect(parts.toSet().length, lessThan(parts.length));
      });
      expect(page.loads, loads, reason: 'it is the page of before that asked');
      expect(await page.text(), isNot(contains('Adicionar aparelho')));
    }

    /// For longer than the page takes to load itself again.
    Future<void> staysFor6s(_Page page, {required String not}) async {
      final loads = page.loads;
      for (var i = 0; i < 12; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 500));
        expect(page.loads, loads);
        final said = await page.text();
        for (final words in [not, updated, arrived]) {
          expect(said, isNot(contains(words)));
        }
      }
    }

    test('runs no part of it, loads itself again once, and is whole', () async {
      final (service, page, web) = await opened('newer');
      await changes(service, page, web);
      await refusesPart(page);
      await page.loadsItself(not: 'Adicionar aparelho');
      page.mayFail = false;
      await page.says('Adicionar aparelho');
      await staysFor6s(page, not: 'Sem conexão');
      await page.says('Adicionar aparelho');
      page.isClean();
    });

    test('keeps a text that was not sent until the owner lets it go', () async {
      final (service, page, web) = await opened('unsent');
      const field = r'^Mensagem para Nino$';
      await page.press(r'^Nino', () => page.shows('textbox', field));
      await page.write(field, 'Ainda não enviei');
      await changes(service, page, web);
      await refusesPart(page);
      await page.says('Envie ou copie o que você escreveu');
      await staysFor6s(page, not: 'Adicionar aparelho');

      // It is still there, for who goes back to it.
      await page.goTo('#/c/$_nino');
      await page.holds(field, 'Ainda não enviei');
      await refusesPart(page);
      await page.press(
        r'^Recarregar$',
        () => page.shows('button', r'^Confirmar: recarregar$'),
      );
      await page.says('O texto que você escreveu vai se perder.');
      final loads = page.loads;
      await page.press(
        r'^Confirmar: recarregar$',
        () async => page.loads > loads,
      );
      await page.opensAgain();
      page.mayFail = false;
      await page.says('Adicionar aparelho');
      expect(page.loads, loads + 1);
      page.isClean();
    });
  });
}
