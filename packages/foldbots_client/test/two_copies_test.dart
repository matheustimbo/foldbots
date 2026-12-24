// Two copies of the app over one store, as two tabs of a browser or two windows of a desktop: what
// one keeps of a bot or a channel is not the other's to take away.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

import 'support/scenario.dart';
import 'support/service.dart';
import 'support/setup.dart';

const _five = Five(
  abilities: [
    AbilityKnown.makeBots,
    AbilityKnown.existingFolders,
    AbilityKnown.channels,
  ],
);

/// A copy, with a service of its own behind it: only the store is shared.
Future<Setup> _copy(Memory kept) => setUpClient(newBot: kept, five: _five);
Future<Setup> _channelCopy(Memory kept) =>
    setUpClient(newChannel: kept, five: _five);

void _type(Setup s, String name) {
  s.client.openDraft();
  s.client.changeDraft((d, _) => d.copyWith(name: name, job: 'Textos'));
}

/// Asks for a bot, and gets no answer.
Future<void> _ask(Setup s, String name) async {
  _type(s, name);
  s.service.hold(MakeBot);
  expect(s.client.makeBot(), isTrue);
  await s.clock.settle();
}

Future<void> _askChannel(Setup s, String name) async {
  s.service.hold(MakeChannel);
  _fillChannel(s, name);
  expect(s.client.saveChannel(), isTrue);
  await s.clock.settle();
}

void _fillChannel(Setup s, String name) {
  s.client.openChannel(null);
  s.client.changeChannel(
    (d) => d.copyWith(name: name, botIds: const [bento, coral]),
  );
}

void main() {
  group('a copy that opens the page of a new bot', () {
    test('and types nothing leaves the draft of the other', () async {
      final kept = Memory();
      final (one, other) = (await _copy(kept), await _copy(kept));
      _type(one, 'Nuno');
      other.client.openDraft();
      one.client.stop();
      other.client.leaveDraft();
      final next = await _copy(kept);
      expect(next.state.draft?.name, 'Nuno');
    });

    test('and types nothing leaves what the other asked for, which goes '
        'again', () async {
      final kept = Memory();
      final (one, other) = (await _copy(kept), await _copy(kept));
      await _ask(one, 'Nuno');
      other.client.openDraft();
      one.client.stop();
      other.client.leaveDraft();
      final next = await _copy(kept);
      expect(next.service.received<MakeBot>().single.name, 'Nuno');
    });

    test('and types takes the place of a draft, and never of what was asked '
        'for', () async {
      final kept = Memory();
      final (one, other) = (await _copy(kept), await _copy(kept));
      _type(one, 'Nuno');
      _type(other, 'Lia');
      expect(kept.kept, allOf(contains('Lia'), isNot(contains('Nuno'))));

      // The other presses: what is asked for goes before what is only typed.
      one.service.hold(MakeBot);
      one.client.makeBot();
      await one.clock.settle();
      other.client.changeDraft((d, _) => d.copyWith(name: 'Lia Maria'));
      expect(kept.kept, allOf(contains('Nuno'), isNot(contains('Lia'))));

      // Nor of one that was asked for later.
      await _ask(other, 'Lia Rosa');
      expect(kept.kept, allOf(contains('Nuno'), isNot(contains('Lia'))));

      // Once it is answered there is room again.
      one.service.letGo();
      await one.clock.settle();
      expect(kept.kept, isNull);
    });

    test('keeps its own draft from the next change on, once what the other '
        'asked for was answered', () async {
      final kept = Memory();
      final (one, other) = (await _copy(kept), await _copy(kept));
      await _ask(one, 'Nuno');
      _type(other, 'Lia');
      await other.clock
          .settle(); // its folder is looked at, which is a change too
      one.service.letGo();
      await one.clock.settle();
      expect(kept.kept, isNull);
      other.client.changeDraft((d, _) => d.copyWith(name: 'Lia Maria'));
      expect(kept.kept, contains('Lia Maria'));
    });
  });

  test('a copy whose draft says the same as before leaves what the other '
      'typed since', () async {
    final kept = Memory();
    final (one, other) = (await _copy(kept), await _copy(kept));
    _type(one, 'Nuno');
    await one.clock.settle();
    _type(other, 'Lia');
    one.client.changeDraft((d, _) => d.copyWith());
    expect(kept.kept, contains('Lia'));
  });

  test('a copy whose bot or draft is in memory alone never says that it is '
      'kept, and that to close it loses it', () async {
    final kept = Memory();
    final (one, other) = (await _copy(kept), await _copy(kept));
    expect(other.client.losesOnClosing, isFalse);
    _type(other, 'Lia');
    expect(other.client.losesOnClosing, isFalse);
    expect(other.client.leaveDraft(), isTrue);

    await _ask(one, 'Nuno');
    expect(one.client.losesOnClosing, isFalse);
    expect(one.client.leaveDraft(), isTrue);
    other.client.changeDraft((d, _) => d.copyWith(name: 'Lia Maria'));
    expect(other.client.losesOnClosing, isTrue);
    expect(other.client.leaveDraft(), isFalse);
    expect(other.state.draft?.name, 'Lia Maria');

    await _ask(other, 'Lia Rosa');
    expect(other.client.losesOnClosing, isTrue);
    expect(other.client.leaveDraft(), isFalse);
  });

  test('a copy that hears late that a bot was made leaves the next draft of '
      'the other', () async {
    final kept = Memory();
    final one = await _copy(kept);
    await _ask(one, 'Nuno');
    final other = await _copy(kept); // it asks too, under the same id
    expect(other.state.making?.status, isA<Accepted>());
    expect(kept.kept, isNull);
    _type(other, 'Lia');
    await other.clock.settle();
    one.service.letGo();
    await one.clock.settle();
    expect(one.state.making?.status, isA<Accepted>());
    expect(kept.kept, contains('Lia'));
  });

  test('what another version of the app kept stays until there is something '
      'to keep', () async {
    final kept = Memory()..kept = '{"version":9}';
    final channel = Memory()..kept = 'of another version';
    final one = await _copy(kept);
    one.client.openDraft();
    one.client.leaveDraft();
    expect(kept.kept, '{"version":9}');
    kept.kept = '{"version":1,"draft":null,"asked":{"text":"{}"}}';
    _type(one, 'Nuno');
    expect(kept.kept, contains('Nuno'));
    final other = await _channelCopy(channel);
    channel.kept = 'of one more version';
    await _askChannel(other, 'abertura');
    expect(channel.kept, contains('abertura'));
  });

  group('a channel that one copy asked for', () {
    test('stays when the other opens the page, asks for one, and hears of '
        'it', () async {
      final kept = Memory();
      final (one, other) = (await _channelCopy(kept), await _channelCopy(kept));
      await _askChannel(one, 'abertura');
      other.client.openChannel(null);
      other.client.leaveChannel(null);
      expect(kept.kept, contains('abertura'));
      await _askChannel(other, 'vendas');
      expect(kept.kept, contains('abertura'));
      other.client.leaveChannel(null);
      one.client.leaveChannel(null);
      expect(other.client.losesOnClosing, isTrue);
      expect(one.client.losesOnClosing, isFalse);
      other.service.letGo();
      await other.clock.settle();
      other.client.endChannelAct(null);
      one.client.stop();
      final next = await _channelCopy(kept);
      expect(next.service.received<MakeChannel>().single.name, 'abertura');
      expect(kept.kept, isNull);
    });
  });
}
