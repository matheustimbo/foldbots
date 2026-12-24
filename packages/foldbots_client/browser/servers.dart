// The servers that browser_test.dart talks to, outside the browser. It says over the channel what it
// wants of them, and hears what they were asked.
import 'package:stream_channel/stream_channel.dart';

import '../test/support/socket_server.dart';

Future<void> hybridMain(StreamChannel<Object?> channel) async {
  final sockets = await SocketServer.serve((connection) {
    channel.sink.add({'key': connection.key});
    return (
      text: (text) => switch (text) {
        'close' => connection.close(4000, 'goingAway'),
        'binary' => connection.sendBinary([1, 2, 3]),
        _ => connection.send('heard $text'),
      },
      closed: () => channel.sink.add({'closed': true}),
    );
  });
  // The page of the tests is of another origin than these, which the service's own page is not.
  const open = {
    'access-control-allow-origin': '*',
    'access-control-allow-headers': 'content-type',
  };
  final door = await DoorServer.serve(200, headers: open, body: '{"a":"é"}');
  final elsewhere = await DoorServer.serve(200, headers: open);
  final redirects = await DoorServer.serve(
    200,
    headers: open,
    redirectsTo: elsewhere.address.replace(scheme: 'http', path: '/pair'),
  );
  final silent = await SilentServer.serve();
  channel.sink.add({
    'socket': '${sockets.address}',
    'door': '${door.address}',
    'redirects': '${redirects.address}',
    'silent': '${silent.address}',
  });
  await for (final _ in channel.stream) {
    channel.sink.add({
      'door': [
        for (final a in door.heard)
          if (a.method == 'POST') [a.path, a.type, a.authorization, a.body],
      ],
      'elsewhere': elsewhere.heard.length,
    });
  }
  await Future.wait([
    sockets.close(),
    door.close(),
    elsewhere.close(),
    redirects.close(),
    silent.close(),
  ]);
}
