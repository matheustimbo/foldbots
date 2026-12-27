import 'dart:io';

import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

const _bot = BotId('b 1');
const _channel = ChannelId('c/1');
const _task = TaskId('t/1');
const _routine = RoutineId('r/1');

void main() {
  group('the hashes', () {
    test('are those of the React app', () {
      final source = File('../web/src/ui/route.ts').readAsStringSync();
      final table = RegExp(r'const HASHES = \{(.*?)\}', dotAll: true).firstMatch(source)![1]!;
      final react = {for (final m in RegExp(r'(\w+): "([^"]+)"').allMatches(table)) m[1]!: m[2]!};
      expect({for (final place in FixedRoute.values) place.name: place.hash}, react);
    });

    test('lead back to the place that wrote them', () {
      const places = [
        ...FixedRoute.values,
        TalkRoute(_channel),
        EditChannelRoute(_channel),
        EditBotRoute(EditPart.all, _bot),
        EditBotRoute(EditPart.face, _bot, back: _channel),
        EditBotRoute(EditPart.folder, _bot, back: _channel),
        TasksRoute(),
        TasksRoute(of: _bot),
        TaskRoute(_task),
        TaskRoute(_task, of: _bot),
        RoutinesRoute(),
        RoutinesRoute(of: _bot),
        RoutineRoute(_routine),
        RoutineRoute(_routine, of: _bot),
        EditRoutineRoute(_routine),
        EditRoutineRoute(_routine, of: _bot),
        NewRoutineRoute(),
        NewRoutineRoute(of: _bot),
      ];
      for (final place in places) {
        expect(AppRoute.of(place.hash), place, reason: place.hash);
      }
    });

    test('are written as the React app writes them', () {
      expect(const TalkRoute(_channel).hash, '#/c/c%2F1');
      expect(const EditChannelRoute(_channel).hash, '#/c/c%2F1/editar');
      expect(const EditBotRoute(EditPart.face, _bot, back: _channel).hash, '#/bot/b%201/rosto?c=c%2F1');
    });

    test('that name nothing lead home', () {
      for (final hash in ['', '#', '#/', '#/nada', '#/c/', '#/bot/b1/outra', '#/ajustes/']) {
        expect(AppRoute.of(hash), FixedRoute.home, reason: hash);
      }
      expect(AppRoute.of('#/c/%'), const TalkRoute(ChannelId('%')), reason: 'one that does not decode is not a crash');
    });
  });

  test('each place knows the one above it', () {
    expect(FixedRoute.addDevice.parent, FixedRoute.devices);
    expect(FixedRoute.look.parent, FixedRoute.settings);
    expect(FixedRoute.botFace.parent, FixedRoute.newBot);
    expect(const EditChannelRoute(_channel).parent, const TalkRoute(_channel));
    expect(
      const EditBotRoute(EditPart.face, _bot, back: _channel).parent,
      const EditBotRoute(EditPart.all, _bot, back: _channel),
    );
    expect(const EditBotRoute(EditPart.all, _bot, back: _channel).parent, const TalkRoute(_channel));
    expect(const EditBotRoute(EditPart.all, _bot).parent, FixedRoute.home);
    expect(const TaskRoute(_task, of: _bot).parent, const TasksRoute(of: _bot));
    expect(const TasksRoute(of: _bot).parent, FixedRoute.home);
    expect(const EditRoutineRoute(_routine, of: _bot).parent, const RoutineRoute(_routine, of: _bot));
    expect(const RoutineRoute(_routine, of: _bot).parent, const RoutinesRoute(of: _bot));
    expect(const NewRoutineRoute(of: _bot).parent, const RoutinesRoute(of: _bot));
    expect(const RoutinesRoute(of: _bot).parent, FixedRoute.home);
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
      expect((router.value, router.last, history.length), (const TalkRoute(_channel), FixedRoute.home, 2));
      router.up();
      expect((router.value, history.length), (FixedRoute.home, 1));
      expect(heard, [const TalkRoute(_channel), FixedRoute.home]);
    });

    test('beside the list takes the place of where it was', () {
      router.go(const TalkRoute(_channel), beside: true);
      expect((router.value, history.length), (const TalkRoute(_channel), 1));
      router.up();
      expect((router.value, history.length), (FixedRoute.home, 1));
    });

    test('goes up from an address that was opened there, with no step to undo', () {
      open('#/ajustes/aparelhos/adicionar');
      router.up();
      expect((router.value, history.length), (FixedRoute.devices, 1));
    });

    test('goes from the page of a channel back to the list that opened it', () {
      router.go(const EditChannelRoute(_channel), beside: false);
      router.up();
      expect(router.value, FixedRoute.home);
    });

    test('and from the page of a channel to its conversation, when that opened it', () {
      router.go(const TalkRoute(_channel), beside: false);
      router.go(const EditChannelRoute(_channel), beside: false);
      router.up();
      expect(router.value, const TalkRoute(_channel));
    });

    test('says nothing when the place is the same', () {
      router.go(FixedRoute.home, beside: true);
      expect(heard, isEmpty);
    });

    test('leaves everything for the home', () {
      open('#/c/c1');
      router.leaveAll();
      expect((router.value, history.cameFrom), (FixedRoute.home, null));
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
