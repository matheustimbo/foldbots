import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:app/platform/device.dart';
import 'package:app/platform/device_native.dart';
import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/safe/safe_store.dart';
import 'package:app/platform/service_native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../app_kit.dart';
import '../pair_service.dart';
import 'memory_place.dart';

/// A device that is in at one service, which nothing answers for any more, and gets another link.
void main() {
  late PairService first;
  late PairService other;
  late TestDevice device;
  late MemoryPlace place;
  final open = <WayIn>{};

  WayIn made({ThisDevice? on, MemoryPlace? at, Duration patience = SafeCredentialStore.patienceOfOwner}) {
    final way = WayIn(on ?? device, at ?? place, name: 'FoldBots no iPhone', patience: patience);
    open.add(way);
    return way;
  }

  void close(WayIn way) {
    if (open.remove(way)) way.dispose();
  }

  Future<void> until(bool Function() isSo, [String what = 'it']) async {
    final waited = Stopwatch()..start();
    while (!isSo()) {
      if (waited.elapsed > const Duration(seconds: 10)) fail('$what never came');
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
  }

  FoldClient? clientOn(WayIn way) => switch (way.now) {
    WayOpen(:final client) => client,
    _ => null,
  };
  Entry? entryOn(WayIn way) => clientOn(way)?.state.entry;
  bool isIn(WayIn way, String origin) => clientOn(way)?.origin == origin && clientOn(way)!.state.space != null;

  Future<void> useLink(WayIn way, String link) async {
    await way.use(readPairingLink(link)!);
    await until(() => entryOn(way) is EntryNaming, 'the name');
  }

  /// Uses a link, names the device, and waits for the space of [origin].
  Future<void> comeIn(WayIn way, String link, String origin) async {
    await useLink(way, link);
    clientOn(way)!.enter('iPhone da Lia');
    await until(() => isIn(way, origin), 'the space');
  }

  bool hasToken(MemoryPlace place, String origin) => place.texts[origin]?.contains('"token"') ?? false;

  setUp(() async {
    first = await PairService.open();
    other = await PairService.open();
    device = TestDevice();
    place = MemoryPlace();
    final way = made();
    await way.start();
    await comeIn(way, first.link(), first.origin);
    close(way);
  });
  tearDown(() async {
    open.toList().forEach(close);
    await first.close();
    await other.close();
  });

  /// What is kept for the service of [origin], under its name.
  String? kept(String name, String origin) => device.kept['$name $origin'];

  /// Fills in a bot at the first service, asks for it and for a channel with no connection, and closes the app.
  Future<void> askAway() async {
    final way = made();
    await way.start();
    await until(() => isIn(way, first.origin));
    final client = clientOn(way)!;
    first.door.answersOnly((status: 503, body: ''));
    first.service.refuseConnections(refuse: true);
    first.service.dropConnections();
    await until(() => client.state.status != ConnectionStatus.live);
    client.openDraft();
    client.changeDraft(
      (draft, _) => draft.copyWith(name: 'Lina', job: 'Cuidar das notas', folder: (const FreshPick(),)),
    );
    expect(client.makeBot(), isTrue);
    close(way);
    expect(kept('foldbots.newBot', first.origin), allOf(contains('Lina'), contains('"asked":{')));
  }

  group('a link that comes to nothing leaves the device as it was:', () {
    /// Everything that is kept, and it opens the first service again.
    Future<void> isAsBefore(WayIn way, Map<String, String> texts, Map<String, String> keeps) async {
      expect(way.canGoBack, isTrue);
      await way.goBack();
      await until(() => isIn(way, first.origin), 'the first space');
      expect(place.texts, texts);
      expect(device.kept, keeps);
      expect(way.canGoBack, isFalse);
    }

    for (final (why, link, spoil) in <(String, String Function(), void Function())>[
      ('unknown', () => '${other.origin}/pair#${'X' * 22}', () {}),
      ('over', () => other.link(), () => other.door.endLinks()),
      ('cut', () => '${other.origin}/pair#CC', () {}),
      ('refused, with no room', () => other.link(), () => other.door.full = true),
    ]) {
      test(why, () async {
        device.keep('foldbots.newBot ${first.origin}', '{"version":1,"draft":null,"asked":null}');
        final (texts, keeps) = ({...place.texts}, {...device.kept});
        final way = made();
        await way.start();
        final code = link();
        spoil();
        await way.use(readPairingLink(code)!);
        await until(() => entryOn(way) is EntryNaming || entryOn(way) is EntryBarred);
        if (entryOn(way) is EntryNaming) clientOn(way)!.enter('iPhone da Lia');
        await until(() => entryOn(way) is EntryBarred, 'the refusal');
        expect(device.kept[WayIn.serviceKey], first.origin);
        expect(place.texts[first.origin], texts[first.origin]);
        await isAsBefore(way, texts, keeps);
      });
    }

    test('used by another device', () async {
      final code = other.link();
      final stranger = made(on: TestDevice(), at: MemoryPlace());
      await stranger.start();
      await comeIn(stranger, code, other.origin);
      final (texts, keeps) = ({...place.texts}, {...device.kept});
      final way = made();
      await way.start();
      await useLink(way, code);
      clientOn(way)!.enter('iPhone da Lia');
      await until(() => entryOn(way) is EntryBarred);
      await isAsBefore(way, texts, keeps);
    });

    test('nobody is there', () async {
      final (texts, keeps) = ({...place.texts}, {...device.kept});
      final link = other.link();
      await other.close();
      final way = made();
      await way.start();
      await way.use(readPairingLink(link)!);
      await until(() => clientOn(way)?.state.status == ConnectionStatus.offline);
      await isAsBefore(way, texts, keeps);
    });

    test('the owner goes back before naming the device', () async {
      final (texts, keeps) = ({...place.texts}, {...device.kept});
      final way = made();
      await way.start();
      await useLink(way, other.link());
      await isAsBefore(way, texts, keeps);
      expect(other.asked, isNot(contains('/pair')));
      expect(other.door.devices, 0);
    });

    test('the place does not keep the login', () async {
      final before = place.texts[first.origin];
      final way = made();
      await way.start();
      await useLink(way, other.link());
      place.writeFails = SafeTrouble.shut;
      clientOn(way)!.enter('iPhone da Lia');
      await until(() => entryOn(way) is EntryBarred);
      expect((entryOn(way)! as EntryBarred).why, BarredHere.notKept);
      expect(place.texts[first.origin], before);
      expect(device.kept[WayIn.serviceKey], first.origin);
      place.writeFails = null;
      await way.goBack();
      await until(() => isIn(way, first.origin));
      expect(place.texts.keys, [first.origin]);
    });
  });

  test('the old login is there until the new one is kept, and then it is gone', () async {
    final way = made();
    await way.start();
    await useLink(way, other.link());
    expect(hasToken(place, first.origin), isTrue);
    expect(hasToken(place, other.origin), isFalse);
    clientOn(way)!.enter('iPhone da Lia');
    await until(() => isIn(way, other.origin));
    await until(() => !place.texts.containsKey(first.origin), 'the end of the old login');
    expect(hasToken(place, other.origin), isTrue);
    expect(device.kept.values.where((text) => text.contains(first.origin)), isEmpty);
    expect(way.canGoBack, isFalse);
    close(way);

    final next = made();
    await next.start();
    await until(() => isIn(next, other.origin));
  });

  for (final (what, byLink) in [('the way back', false), ('a third link', true)]) {
    test('$what does not end the move with a login that is in memory alone', () async {
      final before = place.texts[first.origin];
      final way = made(patience: const Duration(milliseconds: 100));
      await way.start();
      await useLink(way, other.link());
      other.service.refuseConnections(refuse: true);
      place.hangs.add('write');
      clientOn(way)!.enter('iPhone da Lia');
      await until(() => way.now is WayOpen && (way.now as WayOpen).mustSay, 'the word that nothing is kept');
      place.hangs.clear();
      if (byLink) {
        final third = await PairService.open();
        addTearDown(third.close);
        await useLink(way, third.link());
        await pumpEventQueue();
      } else {
        await way.goBack();
        await until(() => isIn(way, first.origin), 'the first space');
      }
      expect(place.texts[first.origin], before);
      expect(device.kept[WayIn.serviceKey], first.origin);
      close(way);
      final next = made();
      await next.start();
      await until(() => isIn(next, first.origin), 'the first space, opened again');
    });
  }

  for (final (what, status) in [('says that anyone is in', 204), ('has no door, and gives a space', 404)]) {
    test('an address that $what, and gives no login, takes nothing from the first', () async {
      other.always = status;
      final before = {...place.texts};
      final way = made();
      await way.start();
      await way.use(readPairingLink(other.link())!);
      await until(() => status == 204 ? entryOn(way) is EntryAlreadyIn : isIn(way, other.origin));
      if (status == 204) {
        clientOn(way)!.goOn();
        await until(() => isIn(way, other.origin));
      }
      await pumpEventQueue();
      expect(place.texts[first.origin], before[first.origin]);
      expect(device.kept[WayIn.serviceKey], first.origin);
      close(way);
      final next = made();
      await next.start();
      await until(() => isIn(next, first.origin), 'the first space');
      expect(place.texts, before);
    });
  }

  group('let in, and the space did not come yet:', () {
    /// The other service lets the device in, and then does not answer.
    Future<WayIn> letIn() async {
      final way = made();
      await way.start();
      await useLink(way, other.link());
      other.service.refuseConnections(refuse: true);
      clientOn(way)!.enter('iPhone da Lia');
      await until(() => hasToken(place, other.origin) && entryOn(way) is EntryPaired, 'the login');
      await pumpEventQueue();
      return way;
    }

    Future<void> goesBack(WayIn way) async {
      expect(way.canGoBack, isTrue);
      await way.goBack();
      await until(() => isIn(way, first.origin), 'the first space');
      expect(place.texts.keys, [first.origin]);
      expect(device.kept, {WayIn.serviceKey: first.origin});
    }

    test('the way back leads to the first service, and forgets the other', () async {
      final way = await letIn();
      expect(device.kept[WayIn.serviceKey], first.origin);
      expect(hasToken(place, first.origin), isTrue);
      await goesBack(way);
    });

    test('the way back holds when the other login could not be erased', () async {
      final way = await letIn();
      place.forgetFails = SafeTrouble.shut;
      await way.goBack();
      await until(() => isIn(way, first.origin), 'the first space');
      close(way);
      place.forgetFails = null;
      final next = made();
      await next.start();
      await until(() => isIn(next, first.origin), 'the first space, opened again');
      expect(place.texts.keys, [first.origin]);
      expect(device.kept, {WayIn.serviceKey: first.origin});
    });

    test('killed, it goes on with the link that is spent, and still has the way back', () async {
      close(await letIn());
      final next = made();
      await next.start();
      expect(clientOn(next)!.origin, other.origin);
      expect(hasToken(place, first.origin), isTrue);
      await goesBack(next);
    });

    test('killed, and a third link is used: the login of the other does not stay behind', () async {
      close(await letIn());
      final third = await PairService.open();
      addTearDown(third.close);
      final next = made();
      await next.start();
      expect(clientOn(next)!.origin, other.origin);
      await useLink(next, third.link());
      expect(place.texts.keys, unorderedEquals([first.origin, third.origin]));
      expect(hasToken(place, first.origin), isTrue);
      await goesBack(next);
    });

    test('killed, it moves as soon as the space comes', () async {
      close(await letIn());
      other.service.refuseConnections(refuse: false);
      final next = made();
      await next.start();
      await until(() => isIn(next, other.origin));
      await until(() => !place.texts.containsKey(first.origin), 'the end of the old login');
      expect(device.kept, {WayIn.serviceKey: other.origin});
      expect(next.canGoBack, isFalse);
    });
  });

  for (final note in ['', 'x', 'a b c', 'a b']) {
    test('a note that says nothing, "$note", is no move', () async {
      final texts = {...place.texts};
      device.keep(WayIn.movingKey, note);
      final way = made();
      await way.start();
      await until(() => isIn(way, first.origin));
      expect(place.texts, texts);
      expect(device.kept, {WayIn.serviceKey: first.origin});
      device.keep(WayIn.movingKey, note);
      await comeIn(way, other.link(), other.origin);
    });
  }

  test('a broken login of the other service does not stop the start at the first', () async {
    device.keep(WayIn.movingKey, '${first.origin} ${other.origin}');
    place.texts[other.origin] = 'broken';
    final way = made();
    await way.start();
    await until(() => isIn(way, first.origin));
    expect(hasToken(place, first.origin), isTrue);
    await comeIn(way, other.link(), other.origin);
  });

  test('the space of the other, with its login in memory alone, takes nothing from the first', () async {
    final before = place.texts[first.origin];
    final way = made(patience: const Duration(milliseconds: 100));
    await way.start();
    await useLink(way, other.link());
    place.hangs.add('write');
    clientOn(way)!.enter('iPhone da Lia');
    await until(() => isIn(way, other.origin));
    await pumpEventQueue();
    expect(place.texts[first.origin], before);
    expect(device.kept[WayIn.serviceKey], first.origin);
  });

  test('an old login at the other service does not stand for a link that it refused', () async {
    place.texts[other.origin] = '{"key":"${'k' * 64}","token":"${'t' * 43}"}';
    final (texts, keeps) = ({...place.texts}, {...device.kept});
    final way = made();
    await way.start();
    await useLink(way, '${other.origin}/pair#${'X' * 22}');
    clientOn(way)!.enter('iPhone da Lia');
    await until(() => entryOn(way) is EntryBarred, 'the refusal');
    await way.goBack();
    await until(() => isIn(way, first.origin), 'the first space');
    expect(place.texts, texts);
    expect(device.kept, keeps);
  });

  test('the old login is not erased before the new address is written', () async {
    final written = Completer<void>();
    device.written = written.future;
    final way = made();
    await way.start();
    await comeIn(way, other.link(), other.origin);
    await pumpEventQueue();
    expect(hasToken(place, first.origin), isTrue);
    written.complete();
    await until(() => !place.texts.containsKey(first.origin), 'the end of the old login');
  });

  test('a bot filled in for the other service is not written over', () async {
    await askAway();
    final own = kept('foldbots.newBot', first.origin)!.replaceAll('Lina', 'Rosa');
    device.keep('foldbots.newBot ${other.origin}', jsonEncode((jsonDecode(own) as Map)..remove('asked')));
    first.service.refuseConnections(refuse: false);
    first.door.answersAgain();
    // It asks nothing of the first on the way.
    first.service.refuseConnections(refuse: true);
    final way = made();
    await way.start();
    await comeIn(way, other.link(), other.origin);
    await until(() => !place.texts.containsKey(first.origin));
    expect(kept('foldbots.newBot', other.origin), allOf(contains('Rosa'), isNot(contains('Lina'))));
    expect(kept('foldbots.newBot', first.origin), contains('Lina'));
  });

  test('a copy that is still at the first service does not take the new address away', () async {
    final folder = await Directory.systemTemp.createTemp('foldbots-copies');
    addTearDown(() => folder.delete(recursive: true));
    final file = File('${folder.path}/kept.json')..writeAsStringSync(jsonEncode(device.kept));
    final stays = made(on: NativeDevice(file));
    await stays.start();
    await until(() => isIn(stays, first.origin));
    final goes = made(on: NativeDevice(file));
    await goes.start();
    await comeIn(goes, other.link(), other.origin);
    await until(() => !place.texts.containsKey(first.origin), 'the end of the old login');
    // The owner removes the old device where it was.
    first.remove();
    await until(() => entryOn(stays) is EntryBarred, 'the removal');
    await pumpEventQueue();
    close(stays);
    close(goes);
    final next = made(on: NativeDevice(file));
    await next.start();
    await until(() => isIn(next, other.origin), 'the new space');
  });

  test('an old login that could not be erased is erased at the next start', () async {
    final way = made();
    await way.start();
    place.forgetFails = SafeTrouble.shut;
    await comeIn(way, other.link(), other.origin);
    await until(() => place.asked.contains('forget'));
    close(way);
    expect(place.texts, contains(first.origin));
    place.forgetFails = null;
    final next = made();
    await next.start();
    await until(() => isIn(next, other.origin));
    expect(place.texts.keys, [other.origin]);
  });

  test('a new link to the address it has keeps its one login', () async {
    final way = made();
    await way.start();
    await way.use(readPairingLink(first.link('D' * 22))!);
    await until(() => entryOn(way) is EntryAlreadyIn);
    expect(way.canGoBack, isFalse);
    clientOn(way)!.goOn();
    await until(() => isIn(way, first.origin));
    expect(place.texts.keys, [first.origin]);
    expect(hasToken(place, first.origin), isTrue);
  });

  for (final (which, moved) in [('the same service at another address', true), ('another service', false)]) {
    test('$which: what was filled in stays, and nothing that was asked goes', () async {
      await askAway();
      first.door.answersAgain();
      first.service.refuseConnections(refuse: false);
      final service = moved ? first : other;
      final origin = moved ? first.movedOrigin : other.origin;
      service.service.commands.clear();

      final way = made();
      await way.start();
      await useLink(way, moved ? first.movedLink('D' * 22) : other.link());
      // At the first address it may have gone, as it would with no link. Only what comes from here on is of the new one.
      service.service.commands.clear();
      clientOn(way)!.enter('iPhone da Lia');
      await until(() => isIn(way, origin));
      await until(() => clientOn(way)?.state.draft?.name == 'Lina', 'the draft');
      final state = clientOn(way)!.state;
      expect(state.draft!.job, 'Cuidar das notas');
      expect(state.making?.status, isA<Failed>(), reason: 'the owner is told that it was not made');
      await pumpEventQueue();
      expect(service.service.commands.map((it) => it.command), isNot(contains(isA<MakeBot>())));
      expect(kept('foldbots.newBot', origin), contains('Lina'));
      expect(kept('foldbots.newBot', first.origin), isNull);
      close(way);

      final next = made();
      await next.start();
      await until(() => isIn(next, origin));
      expect(clientOn(next)!.state.draft?.name, 'Lina');
      await pumpEventQueue();
      expect(service.service.commands.map((it) => it.command), isNot(contains(isA<MakeBot>())));
    });
  }

  test('a channel that was asked of the first is not asked of the other, and its name is not lost', () async {
    const asked = CommandEnvelope(
      commandId: CommandId('asked-of-the-first'),
      command: MakeChannel(spaceId: SpaceId('space'), name: 'obra', botIds: [BotId('bot-coral')]),
    );
    // With no word of who asked, the client would send it.
    device.keep(
      'foldbots.newChannel ${first.origin}',
      jsonEncode({
        'version': 1,
        'asked': {'text': jsonEncode(asked.toJson())},
      }),
    );
    first.door.answersOnly((status: 503, body: ''));
    final way = made();
    await way.start();
    await comeIn(way, other.link(), other.origin);
    await until(() => clientOn(way)?.state.channelActs[null]?.status is Failed, 'the word that it was not made');
    await pumpEventQueue();
    expect(other.service.commands.map((it) => it.command), isNot(contains(isA<MakeChannel>())));
  });

  test('what this version cannot read is not carried, and stays where it was', () async {
    device.keep('foldbots.newBot ${first.origin}', '{"version":9}');
    first.door.answersOnly((status: 503, body: ''));
    final way = made();
    await way.start();
    await comeIn(way, other.link(), other.origin);
    await until(() => !place.texts.containsKey(first.origin));
    expect(kept('foldbots.newBot', other.origin), isNull);
    expect(kept('foldbots.newBot', first.origin), '{"version":9}');
  });

  test('killed at any step, the app is in at one of the two, with that login alone and with the draft', () async {
    await askAway();
    first.door.answersAgain();
    first.service.refuseConnections(refuse: false);
    // What is on the device after each change to it, which is where a kill can leave it.
    final steps = <({Map<String, String> kept, Map<String, String> texts})>[];
    void note() => steps.add((kept: {...device.kept}, texts: {...place.texts}));
    device = _Watched(device.kept, note);
    place = _WatchedPlace(place.texts, note);
    note();
    final way = made();
    await way.start();
    await comeIn(way, other.link(), other.origin);
    await until(() => !place.texts.containsKey(first.origin) && !device.kept.containsKey(WayIn.movingKey));
    await until(() => clientOn(way)?.state.draft?.name == 'Lina');
    close(way);

    final ended = <String>[];
    for (final (index, step) in steps.indexed) {
      final (on, at) = (TestDevice(step.kept), MemoryPlace()..texts.addAll(step.texts));
      first.service.commands.clear();
      other.service.commands.clear();
      final next = made(on: on, at: at);
      await next.start();
      final origin = hasToken(at, other.origin) ? other.origin : first.origin;
      await until(
        () => isIn(next, origin),
        'step $index: the space of ${origin == first.origin ? 'the first' : 'the other'}',
      );
      await until(
        () => at.texts.length == 1 && !on.kept.containsKey(WayIn.movingKey),
        'step $index: the end of the move',
      );
      expect(at.texts.keys, [origin], reason: 'step $index');
      expect(on.kept[WayIn.serviceKey], origin, reason: 'step $index');
      expect(on.kept, isNot(contains(WayIn.movingKey)), reason: 'step $index');
      // Where it was asked for it is made, as with no link. Elsewhere it is there to be asked for again.
      await until(
        () => origin == first.origin
            ? first.service.commands.any((it) => it.command is MakeBot)
            : clientOn(next)!.state.draft?.name == 'Lina',
        'step $index: the bot',
      );
      await pumpEventQueue();
      expect(other.service.commands.map((it) => it.command), isNot(contains(isA<MakeBot>())), reason: 'step $index');
      if (ended.isEmpty || ended.last != origin) ended.add(origin);
      close(next);
    }
    expect(ended, [first.origin, other.origin], reason: 'it goes over once, and never back');
  });

  group('the page for another link', () {
    test('changes nothing as it opens and closes, and the app goes on trying', () async {
      final (texts, keeps) = ({...place.texts}, {...device.kept});
      first.service.refuseConnections(refuse: true);
      final way = made();
      await way.start();
      await until(() => clientOn(way)!.state.status == ConnectionStatus.offline);
      final client = clientOn(way)!;
      way.askForLink();
      expect(way.asksForLink, isTrue);
      way.typed.text = 'half a link';
      first.service.refuseConnections(refuse: false);
      client.tryAgain();
      await until(() => client.state.space != null, 'the connection');
      expect(way.asksForLink, isTrue, reason: 'what is being written does not lose its page');
      expect(clientOn(way), same(client));
      way.leaveLink();
      expect(way.asksForLink, isFalse);
      expect(way.typed.text, 'half a link');
      expect(clientOn(way), same(client));
      expect([place.texts, device.kept], [texts, keeps]);
      expect(first.asked.where((path) => path == '/pair'), hasLength(1), reason: 'the first time that it came in');
    });
  });
}

final class _Watched extends TestDevice {
  _Watched(super.kept, this.onChange);
  final void Function() onChange;

  @override
  void keep(String key, String value) {
    super.keep(key, value);
    onChange();
  }

  @override
  void forget(String key, {String? ifIs}) {
    super.forget(key, ifIs: ifIs);
    onChange();
  }
}

final class _WatchedPlace extends MemoryPlace {
  _WatchedPlace(Map<String, String> texts, this.note) {
    this.texts.addAll(texts);
  }
  final void Function() note;

  @override
  Future<void> write(String service, String text) async {
    await super.write(service, text);
    note();
  }

  @override
  Future<void> forget(String service) async {
    await super.forget(service);
    note();
  }
}
