// The client against the real central service, on loopback. Each flow has a service, a store and a
// network of its own. What a flow did is judged by what a second app reads from the service too.
// `mise run client-central` builds the service and runs this.
@Timeout(Duration(minutes: 2))
library;

import 'dart:async';
import 'dart:io';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

import 'lab.dart';

const _bento = ChannelId('ch_bento');
const _nino = ChannelId('ch_nino');
const _approved = 'You said yes, once.';
String _answerTo(String text) =>
    'You said: $text. I am a bot of the lab, and this is all I do.';

/// Both hold the conversation alike, each message once, with nothing on its way.
Future<void> _agree(App one, App other, ChannelId channel) => until(() {
  Object of(App app) => [
    for (final m in app.messages(channel))
      [m.messageId.value, m.text, m.state.toJson()],
  ];
  expect(one.state.outgoing, isEmpty);
  expect(one.messages(channel), isNotEmpty);
  expect(of(one), of(other));
  final ids = one.messages(channel).map((m) => m.messageId);
  expect(ids.toSet(), hasLength(ids.length));
});

/// Two devices, let in one after the other: a new link ends the one before.
Future<(App, App)> _two(Service service) async =>
    (await App.paired(service), await App.paired(service, name: 'Outro'));

void main() {
  test('a device is let in by a link, once, and stays in', () async {
    final service = await Service.start('pair');
    final link = await service.link();
    final phone = MemoryCredentialStore();
    final first = await App.open(service, phone, link: link);
    await first.isLive();
    expect(first.barred, isNull);
    final id = first.state.clientId!;
    expect(first.state.devices!.single.name, 'Celular da Ana');
    first.client.stop();

    // The next run needs no link, and is the same device.
    final next = await App.open(service, phone);
    await next.isLive();
    expect(next.state.clientId, id);

    // The link was used, and a device with none is not let in.
    final late = await App.open(service, MemoryCredentialStore(), link: link);
    await until(
      () => expect(
        late.barred,
        const BarredByService(EntryRefusalKnown.linkUsed),
      ),
    );
    final stranger = await App.open(service, MemoryCredentialStore());
    await until(
      () => expect(
        stranger.barred,
        const BarredByService(EntryRefusalKnown.notPaired),
      ),
    );
    expect(stranger.state.space, isNull);

    // Removed at the computer, it drops what it held.
    await service.command(['remove', await service.idOf('Celular da Ana')]);
    await until(
      () => expect(
        next.barred,
        const BarredByService(EntryRefusalKnown.deviceRemoved),
      ),
    );
    expect(next.state.space, isNull);
    expect(next.state.channels, isEmpty);
  });

  test('the space lists its bots, its conversations and what waits for the '
      'owner', () async {
    final service = await Service.start('lists');
    final app = await App.paired(service);
    final slices = app.client.slices;
    expect(app.state.space?.name, 'Lume');
    expect(
      app.state.bots.map((b) => b.name),
      unorderedEquals(['Bento', 'Lola', 'Nino']),
    );
    expect(app.state.channels, hasLength(4));
    expect(slices.waiting.value, isEmpty);
    app.client.postMessage(_nino, 'ask');
    await until(() => expect(slices.waiting.value, hasLength(1)));
    expect(app.state.requests.single.channelId, _nino);
  });

  test('a message of the owner lands once, and its answer comes in '
      'pieces', () async {
    final service = await Service.start('says');
    final (app, other) = await _two(service);
    await Future.wait([app.show(_nino), other.show(_nino)]);
    final seen = <String>{};
    app.client.listen(() {
      for (final m in app.messages(_nino)) {
        if (m.state == MessageStateKnown.writing) seen.add(m.text);
      }
    });
    const text = 'Olá 👩\u200D💻, uma vez';
    app.client.postMessage(_nino, text);
    await until(() => expect(app.texts(_nino), [text, _answerTo(text)]));
    await _agree(app, other, _nino);
    expect(seen.length, greaterThan(1));
    expect(seen.map(_answerTo(text).startsWith), everyElement(isTrue));

    // More than one message holds.
    final long = 'All work and no play. ' * 1600;
    app.client.postMessage(_nino, 'long');
    await until(() => expect(app.texts(_nino).skip(3).join(), long));
    await _agree(app, other, _nino);
  });

  test('requests are approved, refused, and answered in the owner\'s '
      'words', () async {
    final service = await Service.start('answers');
    final (app, other) = await _two(service);
    await Future.wait([app.show(_nino), other.show(_nino)]);
    Future<void> asked(String word, Choice choice, String then) async {
      app.client.postMessage(_nino, word);
      final BotRequest(:requestId) = await app.request(_nino);
      // The first moment after an answer takes no other: see `answerGuardMs`.
      await until(() => expect(app.client.answer(requestId, choice), isTrue));
      expect(app.client.answer(requestId, choice), isFalse);
      await until(() => expect(app.texts(_nino).last, then));
      await until(() => expect(app.state.requests, isEmpty));
    }

    await asked('ask', PlainChoice.approveOnce, _approved);
    await asked('ask', PlainChoice.deny, 'You said no.');
    await asked('ask', const OwnNote('Hoje não'), 'You said no: Hoje não');
    await asked(
      'question',
      const OwnReplies([
        QuestionReply(chosen: ['bug'], ownWords: 'e a minha'),
        QuestionReply(chosen: []),
      ]),
      'You answered 2 questions.',
    );
    await _agree(app, other, _nino);
    expect(other.state.requests, isEmpty);
  });

  test('a service that starts again loses nothing and doubles '
      'nothing', () async {
    final service = await Service.start('restart');
    final (app, other) = await _two(service);
    await Future.wait([app.show(_bento), other.show(_bento)]);
    final before = app.texts(_bento);
    final said = <String>[];
    void say(String text) {
      said.add(text);
      app.client.postMessage(_bento, text);
    }

    for (final (round, signal) in [
      ProcessSignal.sigterm,
      ProcessSignal.sigkill,
    ].indexed) {
      say('antes $round');
      // In the middle of its answer.
      await until(
        () =>
            expect(app.messages(_bento).last.state, MessageStateKnown.writing),
      );
      say('junto $round');
      await service.end(signal);
      await until(() => expect(app.state.status, isNot(ConnectionStatus.live)));
      expect(app.texts(_bento).take(before.length), before);
      say('parado $round');
      await service.run();
      await app.isLive();
      await until(() {
        final since = app.messages(_bento).skip(before.length);
        expect([
          for (final m in since)
            if (m.author is PersonAuthor) m.text,
        ], said);
        final answers = [
          for (final m in since)
            if (m.author is BotAuthor) m,
        ];
        expect(answers, hasLength(said.length));
        for (final (i, answer) in answers.indexed) {
          final whole = _answerTo(said[i]);
          if (answer.state == MessageStateKnown.failed) {
            // The one that was being written: the service does not say it twice.
            expect(answer.failure, FailureReasonKnown.serviceRestarted);
            expect(whole, startsWith(answer.text));
          } else {
            expect(answer.state, MessageStateKnown.complete);
            expect(answer.text, whole);
          }
        }
      });
    }
    await _agree(app, other, _bento);
  });

  test('a message whose answer was lost with the network lands once', () async {
    final service = await Service.start('lost');
    final (app, other) = await _two(service);
    await app.show(_nino);
    service.wire.losesAnswers = true;
    app.client.postMessage(_nino, 'uma vez');
    // The service has it, and the app cannot know. Its computer says so to nobody but the store, so
    // this waits for as long as the service takes, and then some.
    await Future<void>.delayed(const Duration(seconds: 1));
    expect(app.state.outgoing.single.status, const Sending());
    service.wire
      ..losesAnswers = false
      ..cut();
    await other.show(_nino);
    await until(() => expect(app.texts(_nino), contains(_answerTo('uma vez'))));
    await _agree(app, other, _nino);
    expect(app.texts(_nino), ['uma vez', _answerTo('uma vez')]);
  });

  test('a device lets another in, knows of it, and removes it', () async {
    final service = await Service.start('devices');
    final app = await App.paired(service, name: 'Primeiro');
    app.client.askForLink();
    await until(() => expect(app.state.link, isA<LinkOpen>()));
    final code = (app.state.link! as LinkOpen).code;
    final link = 'http://127.0.0.1:${service.wire.port}/pair#${code.value}';
    final second = await App.open(
      service,
      MemoryCredentialStore(),
      link: link,
      name: 'Segundo',
    );
    await second.isLive();
    final id = second.state.clientId!;
    await until(
      () => expect(
        app.state.link,
        isA<LinkEnded>().having(
          (l) => l.ending,
          'ending',
          isA<LinkUsed>().having((e) => e.clientId, 'clientId', id),
        ),
      ),
    );
    await until(() => expect(app.state.devices, hasLength(2)));
    app.client.removeDevice(id);
    await until(
      () => expect(
        second.barred,
        const BarredByService(EntryRefusalKnown.deviceRemoved),
      ),
    );
    await until(() => expect(app.state.devices, hasLength(1)));
  });

  test('a device brings an update, the other hears who did, and both say why '
      'the service is away until the new version runs', () async {
    final service = await Service.start('update', updates: true);
    final updater = service.updater;
    final phone = await App.paired(service, name: 'Celular');
    final note = await App.paired(service, name: 'Notebook');
    final offer = phone.state.update.now!.offer!;
    expect(offer.changes, ['Um bot em pausa volta mais rápido.']);
    expect(phone.client.slices.presses.value, contains(UpdatePress.start));

    phone.client.startUpdate(offer.offerId);
    final order = await updater.order('start');
    expect(order['offer'], Updater.offered);
    final began = {'run_at': Updater.now, 'run_order': order['number']};
    await updater.says({
      ...began,
      'phase': 'fetching',
      'order': order['number'],
      'answer': 'taken',
    });
    await until(
      () => expect(phone.state.update.asked?.status, const Accepted()),
    );
    UpdateNotice? told(App app) => [
      for (final notice in app.client.slices.notices.value)
        if (notice is UpdateBegunNotice) notice.notice,
    ].firstOrNull;
    await until(() => expect(told(note)?.deviceName, 'Celular'));
    expect(told(phone), isNull);
    for (final (app, who) in [
      (phone, Someone.here),
      (note, const OtherDevice('Celular')),
    ]) {
      await until(
        () => expect(updatePage(app.state.update), isA<PreparingPage>()),
      );
      expect(whoOf(app.state.update.now?.run?.by, app.state.clientId), who);
    }

    await updater.says({'phase': 'changing'});
    final both = [phone, note];
    for (final app in both) {
      await until(
        () => expect(app.client.slices.isChangingVersion.value, true),
      );
    }
    await service.end(ProcessSignal.sigterm);
    for (final app in both) {
      await until(() => expect(app.state.status, isNot(ConnectionStatus.live)));
      expect(app.client.slices.isChangingVersion.value, isTrue);
      expect(app.client.mayLoadAgain(), LoadAgain.notNeeded);
    }
    await updater.says({
      'phase': 'idle',
      'running': '2',
      'running_commit': Updater.offered,
      'run_at': null,
      'run_order': null,
      for (final key in ['offer', 'offer_made', 'change1', 'more_changes'])
        key: null,
      'last_offer': Updater.offered,
      'last_result': 'updated',
      'last_at': Updater.now,
      'last_run_at': began['run_at'],
      'last_run_order': order['number'],
    });
    await service.run();
    for (final app in both) {
      await app.isLive();
      await until(() => expect(app.client.slices.hasNewPage.value, isTrue));
      expect(app.client.slices.isChangingVersion.value, isFalse);
      await until(() => expect(app.client.mayLoadAgain(), LoadAgain.ready));
    }
    // The notice waited for the owner through the change.
    await until(() => expect(told(note)?.deviceName, 'Celular'));
    note.client.dismissUpdateNotice(told(note)!.noticeId);
    await until(() => expect(note.state.update.now?.notices, isEmpty));
    await until(() => expect(phone.state.update.now?.notices, isEmpty));
  });
}
