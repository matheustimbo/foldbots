import 'package:flutter_test/flutter_test.dart';

import 'talk_kit.dart';

// `channel-page.ts`: what was half written in a channel goes with the channel.

void main() {
  const old = ChannelId('old');
  Channel named(String id) => aChannel(id, name: 'Versão', bots: ['bento']);

  testWidgets('a text not sent is forgotten with its channel, and one made again never shows it', (tester) async {
    final client = bento(channels: [named('old')]);
    await showApp(tester, client: client, at: '#/c/old');
    await write(tester, 'Meio escrito');
    await goTo(tester, null);
    expect(wouldLose(tester), isTrue);

    client.event(const ChannelRemoved(channelId: old));
    await tester.pumpAndSettle();
    expect(wouldLose(tester), isFalse);

    for (final id in ['new', 'old']) {
      client.event(ChannelChanged(channel: named(id)));
      await tester.pumpAndSettle();
      await goTo(tester, id);
      expect(inField(tester), '', reason: id);
    }
  });

  testWidgets('a channel that is not there while the connection is away keeps its text', (tester) async {
    final client = bento(channels: [named('old')]);
    await showApp(tester, client: client, at: '#/c/old');
    await write(tester, 'Meio escrito');
    await goTo(tester, null);
    final channels = client.state.channels;
    client.change((state) => state.copyWith(status: ConnectionStatus.offline, channels: []));
    await tester.pumpAndSettle();
    client.change((state) => state.copyWith(status: ConnectionStatus.live, channels: channels));
    await tester.pumpAndSettle();
    await goTo(tester, 'old');
    expect(inField(tester), 'Meio escrito');
  });
}
