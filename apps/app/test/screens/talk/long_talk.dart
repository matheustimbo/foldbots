import 'dart:async';
import 'dart:convert';

import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/talk/log.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

/// A conversation of 5,000 messages, measured by itself: it opens, is read upwards, and hears an answer a word at a
/// time, at its end and with the owner reading higher up. The numbers are written on the screen and to the log.
///
///   flutter run --profile -t test/screens/talk/long_talk.dart
void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final client = FakeClient(_long());
  runApp(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Stack(
        children: [
          FoldBotsApp(client: client, history: deviceHistory(), device: openDevice()),
          IgnorePointer(child: _Bench(client)),
        ],
      ),
    ),
  );
}

const _count = 5000;
const _talk = ChannelId('c1');

/// From one line to a list and a piece of code, as answers are.
const _texts = [
  'Feito. Os 212 testes passaram.',
  'Reproduzi a falha no torre. Troquei a recursão por uma **fila** em `resize.rs`, e o consumo de memória ficou igual '
      'nas três plataformas que testei hoje.',
  'Revisei os passos:\n\n- o caminho antigo saiu\n- o aviso ficou **antes** do comando\n- falta o guia do Android',
  'Rode isto:\n\n```sh\ncurl --fail --output lume.tar.gz https://lume.example/lume.tar.gz\ntar -xf lume.tar.gz\n```',
  'Ótimo. Mantenha o tom curto, e me conte quando terminar a parte das legendas.',
];

ClientState _long() => aState(
  bots: [aBot('bento', name: 'Bento', job: 'Compilação')],
  channels: [
    aChannel('c1', bots: ['bento']),
  ],
  messages: [
    for (var at = 0; at < _count; at++)
      aMessage(
        'm$at',
        channel: 'c1',
        bot: at % 5 == 4 ? null : 'bento',
        text: '${_texts[at % 5]} (${at + 1})',
        sentAt: sampleTime((at - _count) * 600),
      ),
  ],
);

class _Bench extends StatefulWidget {
  const _Bench(this.client);
  final FakeClient client;

  @override
  State<_Bench> createState() => _BenchState();
}

class _BenchState extends State<_Bench> {
  static const _settle = Duration(milliseconds: 1500);
  static const _length = Duration(seconds: 5);

  final _timings = <FrameTiming>[];
  final _said = <String>[];

  @override
  void initState() {
    super.initState();
    unawaited(_run());
  }

  Future<void> _run() async {
    SchedulerBinding.instance.addTimingsCallback(_timings.addAll);
    await Future<void>.delayed(_settle * 2);
    _say(
      '${kReleaseMode ? 'release' : (kProfileMode ? 'profile' : 'debug')} ${kIsWeb ? 'web' : ''}'
      '${kIsWeb ? '' : defaultTargetPlatform.name} ${View.of(context).display.refreshRate.round()} Hz',
    );
    await _measure('open', () async => RouterScope.of(_find<HomeScreen>()!).go(const TalkRoute(_talk), beside: false));
    await _measure('read upwards', _up);
    var at = 0;
    await _measure('a word each 33 ms, higher up', () => _stream('s${at++}'));
    _scroll.jumpTo(0);
    await _measure('a word each 33 ms, at the end', () => _stream('s${at++}'));
    _say('messages built: ${_all<MessageView>().length} of ${_count + 2}');
    SchedulerBinding.instance.removeTimingsCallback(_timings.addAll);
    _say('END');
  }

  Future<void> _up() => _scroll.animateTo(40000, duration: _length, curve: Curves.linear);

  Future<void> _stream(String id) async {
    final client = widget.client;
    const word = ' palavra';
    client.event(
      MessageCreated(
        message: aMessage(id, channel: 'c1', bot: 'bento', text: 'Vou', state: MessageStateKnown.writing),
      ),
    );
    final watch = Stopwatch()..start();
    for (var at = 0; watch.elapsed < _length; at++) {
      client.event(
        MessageAppended(messageId: MessageId(id), channelId: _talk, offset: 3 + at * word.length, text: word),
      );
      await Future<void>.delayed(const Duration(milliseconds: 33));
    }
  }

  Future<void> _measure(String name, Future<void> Function() act) async {
    await Future<void>.delayed(_settle);
    _timings.clear();
    await act();
    // The engine hands the timings over in batches, up to a second late.
    await Future<void>.delayed(_settle);
    List<double> sorted(Duration Function(FrameTiming) of) =>
        [for (final each in _timings) of(each).inMicroseconds / 1000]..sort();
    String at(List<double> all) => all.isEmpty
        ? '-'
        : [.5, .95, 1.0].map((p) => all[(p * (all.length - 1)).round()].toStringAsFixed(1)).join(' / ');
    _say(
      '$name: ${_timings.length} frames, build ${at(sorted((each) => each.buildDuration))} ms, '
      'raster ${at(sorted((each) => each.rasterDuration))} ms',
    );
  }

  void _say(String line) {
    // ignore: avoid_print, it is what this is for.
    print('LONG_TALK ${jsonEncode(line)}');
    setState(() => _said.add(line));
  }

  ScrollPosition get _scroll =>
      (_all<Scrollable>(under: _find<LogView>())
              .map((element) => (element as StatefulElement).state as ScrollableState))
          .first
          .position;

  BuildContext? _find<W extends Widget>() => _all<W>().firstOrNull;
  List<Element> _all<W extends Widget>({BuildContext? under}) {
    final found = <Element>[];
    void visit(Element element) {
      if (element.widget is W) found.add(element);
      element.visitChildren(visit);
    }

    if (under == null) {
      WidgetsBinding.instance.rootElement!.visitChildren(visit);
    } else {
      (under as Element).visitChildren(visit);
    }
    return found;
  }

  @override
  Widget build(BuildContext context) => _said.lastOrNull != 'END'
      ? const SizedBox.shrink()
      : ColoredBox(
          color: const Color(0xFF000000),
          child: SafeArea(
            child: Text(_said.join('\n\n'), style: const TextStyle(color: Color(0xFFFFFFFF), fontSize: 14)),
          ),
        );
}
