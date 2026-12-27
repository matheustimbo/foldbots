// A browser for the scripts beside this one: a Chrome of its own, with a profile that goes away with it, and
// a page served from a folder on a free port of this computer.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// Serves the files of [folder], compressed as a service would, and says what was asked for.
final class Site {
  Site._(this._server, this.address);
  final HttpServer _server;
  final String address;

  /// Each file asked for, with its bytes on the wire.
  final List<({String path, int bytes, int status})> asked = [];

  static Future<Site> serve(String folder) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final site = Site._(server, 'http://127.0.0.1:${server.port}');
    final gzip = GZipCodec(level: 9);
    final ready = <String, List<int>>{};
    server.listen((request) async {
      final path = request.uri.path == '/' ? '/index.html' : request.uri.path;
      final file = File('$folder$path');
      final found = !path.contains('..') && file.existsSync();
      final body = found ? ready[path] ??= gzip.encode(file.readAsBytesSync()) : const <int>[];
      site.asked.add((path: path, bytes: body.length, status: found ? 200 : 404));
      final response = request.response..statusCode = found ? 200 : 404;
      if (found) {
        response.headers
          ..set('content-type', _type(path))
          ..set('content-encoding', 'gzip')
          ..set('cache-control', 'no-cache');
        response.add(body);
      }
      await response.close();
    });
    return site;
  }

  Future<void> close() => _server.close(force: true);

  static String _type(String path) => switch (path.split('.').last) {
    'html' => 'text/html; charset=utf-8',
    'js' || 'mjs' => 'text/javascript',
    'css' => 'text/css',
    'wasm' => 'application/wasm',
    'json' => 'application/json',
    'png' => 'image/png',
    _ => 'application/octet-stream',
  };
}

/// The Chrome of this computer, headless. FOLDBOTS_CHROMIUM names another one.
final class Chrome {
  Chrome._(this._process, this._folder, this._socket);
  final Process _process;

  /// Everything it writes.
  final Directory _folder;
  final WebSocket _socket;
  final _answers = <int, Completer<Map<String, Object?>>>{};
  final _heard = StreamController<Map<String, Object?>>.broadcast();
  var _last = 0;

  static Future<Chrome> open({List<String> flags = const []}) async {
    final program =
        Platform.environment['FOLDBOTS_CHROMIUM'] ??
        (Platform.isMacOS ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : '/usr/bin/chromium');
    final folder = Directory.systemTemp.createTempSync('foldbots-chrome');
    // No keyring and nothing else of whoever runs this: the home and every folder that XDG names are here, and
    // the session's bus, by which a Linux desktop gives out its keyring, has no address.
    final own = {
      for (final name in ['HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME'])
        name: (Directory('${folder.path}/${name.toLowerCase()}')..createSync()).path,
      'XDG_RUNTIME_DIR': folder.path,
      'DBUS_SESSION_BUS_ADDRESS': 'disabled:',
    };
    final process = await Process.start(program, [
      '--headless=new',
      '--remote-debugging-port=0',
      '--user-data-dir=${folder.path}/profile',
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-background-networking',
      '--disable-component-update',
      '--disable-extensions',
      '--use-mock-keychain',
      '--password-store=basic',
      ...flags,
      'about:blank',
    ], environment: own);
    unawaited(process.stdout.drain<void>());
    final address = await process.stderr
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .map((line) => RegExp(r'DevTools listening on (\S+)').firstMatch(line)?[1])
        .firstWhere((address) => address != null)
        .timeout(const Duration(seconds: 20));
    // ignore: close_sinks, `close` below does.
    final socket = await WebSocket.connect(address!);
    final chrome = Chrome._(process, folder, socket);
    socket.listen((data) {
      final message = jsonDecode(data as String) as Map<String, Object?>;
      if (message['id'] case final int id) {
        chrome._answers.remove(id)?.complete(message);
      } else {
        chrome._heard.add(message);
      }
    });
    return chrome;
  }

  Future<Map<String, Object?>> _send(String method, Map<String, Object?> params, [String? session]) async {
    final id = ++_last;
    final answer = _answers[id] = Completer();
    _socket.add(jsonEncode({'id': id, 'method': method, 'params': params, 'sessionId': ?session}));
    final message = await answer.future.timeout(const Duration(seconds: 60));
    if (message['error'] case final error?) throw StateError('$method: $error');
    return message['result']! as Map<String, Object?>;
  }

  /// A page of its own, with no cookie and no cache of another.
  Future<Tab> tab({int width = 390, int height = 844, double scale = 1, bool dark = true}) async {
    final context = (await _send('Target.createBrowserContext', {}))['browserContextId'];
    final target = (await _send('Target.createTarget', {
      'url': 'about:blank',
      'browserContextId': context,
    }))['targetId'];
    final session =
        (await _send('Target.attachToTarget', {'targetId': target, 'flatten': true}))['sessionId']! as String;
    final tab = Tab._(this, session);
    await tab.send('Page.enable');
    await tab.send('Runtime.enable');
    await tab.send('Emulation.setDeviceMetricsOverride', {
      'width': width,
      'height': height,
      'deviceScaleFactor': scale,
      'mobile': false,
    });
    await tab.send('Emulation.setEmulatedMedia', {
      'features': [
        {'name': 'prefers-color-scheme', 'value': dark ? 'dark' : 'light'},
      ],
    });
    return tab;
  }

  Future<void> close() async {
    // By its own way out, so that the programs it started go with it.
    unawaited(_send('Browser.close', {}).then((_) {}, onError: (_) {}));
    await _process.exitCode.timeout(
      const Duration(seconds: 10),
      onTimeout: () {
        _process.kill(ProcessSignal.sigkill);
        return _process.exitCode;
      },
    );
    await _socket.close();
    await _heard.close();
    for (var left = 20; _folder.existsSync(); left--) {
      try {
        _folder.deleteSync(recursive: true);
      } on FileSystemException {
        if (left == 0) rethrow; // One of them is still writing its last.
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
    }
  }
}

final class Tab {
  Tab._(this._chrome, this._session) {
    heard.listen((message) {
      final params = message['params']! as Map<String, Object?>;
      if (message['method'] == 'Runtime.exceptionThrown') errors.add('${params['exceptionDetails']}');
      if (message['method'] == 'Runtime.consoleAPICalled' && params['type'] == 'error') errors.add('${params['args']}');
      if (message['method'] == 'Runtime.consoleAPICalled') {
        said.add(
          [for (final part in params['args']! as List<Object?>) (part! as Map<String, Object?>)['value']].join(' '),
        );
      }
    });
  }
  final Chrome _chrome;
  final String _session;

  /// What the browser tells of the page, for the domains that were enabled.
  Stream<Map<String, Object?>> get heard => _chrome._heard.stream.where((message) => message['sessionId'] == _session);

  /// What went wrong in the page, as its console says it.
  final List<String> errors = [];

  /// Every line of its console.
  final List<String> said = [];

  Future<Map<String, Object?>> send(String method, [Map<String, Object?> params = const {}]) =>
      _chrome._send(method, params, _session);

  Future<void> go(String url) => send('Page.navigate', {'url': url});

  Future<Object?> evaluate(String expression) async {
    final answer = await send('Runtime.evaluate', {
      'expression': expression,
      'returnByValue': true,
      'awaitPromise': true,
    });
    return (answer['result']! as Map<String, Object?>)['value'];
  }

  /// Until [expression] is true in the page, or in the one that takes its place meanwhile.
  Future<void> until(String expression, {Duration within = const Duration(seconds: 30)}) async {
    final end = DateTime.now().add(within);
    Future<bool> holds() async {
      try {
        return await evaluate(expression) == true;
      } on StateError catch (error) {
        // The page went while it was asked.
        if (error.message.contains('navigated or closed')) return false;
        rethrow;
      }
    }

    while (!await holds()) {
      if (DateTime.now().isAfter(end)) throw TimeoutException('$expression\n${errors.join('\n')}');
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
  }

  /// Until the app drew its first frame.
  Future<void> drawn() =>
      until("document.querySelector('flt-glass-pane, flutter-view') !== null && window.__drawn === true");

  /// Notes when the app draws first. Before [go].
  Future<void> watchFirstFrame() => send('Page.addScriptToEvaluateOnNewDocument', {
    'source': "window.addEventListener('flutter-first-frame', () => { window.__drawn = true; window.__drawnAt = performance.now(); });",
  });

  Future<void> shot(String path) async {
    final data = (await send('Page.captureScreenshot', {'format': 'png'}))['data']! as String;
    File(path)
      ..createSync(recursive: true)
      ..writeAsBytesSync(base64Decode(data));
  }
}
