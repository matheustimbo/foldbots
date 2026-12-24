import 'dart:io';

import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

const _bot = BotId('b 1');
const _channel = ChannelId('c/1');

void main() {
  group('the hashes', () {
    test('are those of the React app', () {
      final source = File('../web/src/ui/route.ts').readAsStringSync();
      final table = RegExp(r'const HASHES = \{(.*?)\}', dotAll: true).firstMatch(source)![1]!;
      final react = {for (final m in RegExp(r'(\w+): "([^"]+)"').allMatches(table)) m[1]!: m[2]!};
      expect({for (final place in Place.values) place.name: place.hash}, react);
    });

    test('lead back to the place that wrote them', () {
      const places = [
        ...Place.values,
        TalkRoute(_channel),
        EditChannelRoute(_channel),
        EditBotRoute(BotPart.all, _bot),
        EditBotRoute(BotPart.face, _bot, back: _channel),
        EditBotRoute(BotPart.folder, _bot, back: _channel),
      ];
      for (final place in places) {
        expect(AppRoute.of(place.hash), place, reason: place.hash);
      }
    });

    test('are written as the React app writes them', () {
      expect(const TalkRoute(_channel).hash, '#/c/c%2F1');
      expect(const EditChannelRoute(_channel).hash, '#/c/c%2F1/editar');
      expect(const EditBotRoute(BotPart.face, _bot, back: _channel).hash, '#/bot/b%201/rosto?c=c%2F1');
    });

    test('that name nothing lead home', () {
      for (final hash in ['', '#', '#/', '#/nada', '#/c/', '#/bot/b1/outra', '#/ajustes/']) {
        expect(AppRoute.of(hash), Place.home, reason: hash);
      }
      expect(AppRoute.of('#/c/%'), const TalkRoute(ChannelId('%')), reason: 'one that does not decode is not a crash');
    });
  });

  test('each place knows the one above it', () {
    expect(Place.addDevice.parent, Place.devices);
    expect(Place.look.parent, Place.settings);
    expect(Place.botFace.parent, Place.newBot);
    expect(const EditChannelRoute(_channel).parent, const TalkRoute(_channel));
    expect(
      const EditBotRoute(BotPart.face, _bot, back: _channel).parent,
      const EditBotRoute(BotPart.all, _bot, back: _channel),
    );
    expect(const EditBotRoute(BotPart.all, _bot, back: _channel).parent, const TalkRoute(_channel));
    expect(const EditBotRoute(BotPart.all, _bot).parent, Place.home);
  });

  group('the router', () {
    late MemoryHistory history;
    late AppRouter router;
    late List<AppRoute> heard;

    void open(String hash) {
      history = MemoryHistory(hash);
      router = AppRouter(history);
      heard = [];
      router.addListener(() => heard.add(router.value));
    }

    setUp(() => open('#/'));

    test('on a phone goes one step, which the back undoes', () {
      router.go(const TalkRoute(_channel), beside: false);
      expect((router.value, router.last, history.length), (const TalkRoute(_channel), Place.home, 2));
      router.up();
      expect((router.value, history.length), (Place.home, 1));
      expect(heard, [const TalkRoute(_channel), Place.home]);
    });

    test('beside the list takes the place of where it was', () {
      router.go(const TalkRoute(_channel), beside: true);
      expect((router.value, history.length), (const TalkRoute(_channel), 1));
      router.up();
      expect((router.value, history.length), (Place.home, 1));
    });

    test('goes up from an address that was opened there, with no step to undo', () {
      open('#/ajustes/aparelhos/adicionar');
      router.up();
      expect((router.value, history.length), (Place.devices, 1));
    });

    test('goes from the page of a channel back to the list that opened it', () {
      router.go(const EditChannelRoute(_channel), beside: false);
      router.up();
      expect(router.value, Place.home);
    });

    test('and from the page of a channel to its conversation, when that opened it', () {
      router.go(const TalkRoute(_channel), beside: false);
      router.go(const EditChannelRoute(_channel), beside: false);
      router.up();
      expect(router.value, const TalkRoute(_channel));
    });

    test('says nothing when the place is the same', () {
      router.go(Place.home, beside: true);
      expect(heard, isEmpty);
    });

    test('leaves everything for the home', () {
      open('#/c/c1');
      router.leaveAll();
      expect((router.value, history.cameFrom), (Place.home, null));
    });

    test('closes what is open, the newest first', () {
      final closed = <String>[];
      void first() => closed.add('first');
      void second() => closed.add('second');
      expect(router.closeTop(), isFalse);
      router
        ..opened(first)
        ..opened(second);
      expect(router.closeTop(), isTrue);
      router.closed(second);
      expect(router.closeTop(), isTrue);
      expect(closed, ['second', 'first']);
    });
  });
}
