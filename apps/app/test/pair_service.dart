import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client/foldbots_client.dart';

import '../../../packages/foldbots_client/test/support/door.dart';
import '../../../packages/foldbots_client/test/support/scenario.dart';
import '../../../packages/foldbots_client/test/support/service.dart';

/// The client's stand-in service behind a real port of this computer: its door over HTTP and its socket. For an app that is
/// to be paired with it, by `dart run test/pair_service.dart` or from a test.
final class PairService {
  PairService._(this._server) {
    unawaited(_server.forEach(_serve));
  }

  static Future<PairService> open([int port = 0]) async =>
      PairService._(await HttpServer.bind(InternetAddress.loopbackIPv4, port));

  final HttpServer _server;
  final door = FakeDoor();
  final service = FakeService(awaySpace());
  late final _device = FakeDevice(door);
  final asked = <String>[];

  /// What it answers to every question at its door, whoever asks: one that is no FoldBots, or an old one.
  int? always;

  String get origin => 'http://localhost:${_server.port}';

  /// A new link, for one use.
  String link([String? code]) => '$origin/pair#${door.link(code).code}';

  /// The same service under another address, as after the computer that runs it got another name.
  String get movedOrigin => 'http://127.0.0.1:${_server.port}';
  String movedLink([String? code]) => '$movedOrigin/pair#${door.link(code).code}';

  /// Another device removes the one that came in.
  void remove() {
    door.leave(deviceRemoved);
    service.dropConnections('deviceRemoved');
  }

  Future<void> close() => _server.close(force: true);

  Future<void> _serve(HttpRequest request) async {
    final path = request.uri.path;
    asked.add(path);
    if (WebSocketTransformer.isUpgradeRequest(request)) return _socket(request);
    final response = request.response;
    if (always case final always?) {
      response.statusCode = always;
      return unawaited(response.close());
    }
    if (request.method == 'POST' && (path == '/pair' || path == '/session')) {
      final said = request.headers.value(HttpHeaders.authorizationHeader);
      final answer = await _device.post(
        path == '/pair' ? DoorPath.pair : DoorPath.session,
        await utf8.decodeStream(request),
        token: said == null ? null : DeviceToken(said.substring('Bearer '.length)),
        abort: Abort(),
      );
      response
        ..statusCode = answer.status
        ..write(answer.body);
    } else if (path == '/lab/remove') {
      remove();
    } else if (path == '/lab/link') {
      response.write(link('L${asked.length}'.padRight(22, 'C')));
    } else {
      response.statusCode = HttpStatus.notFound;
    }
    await response.close();
  }

  Future<void> _socket(HttpRequest request) async {
    final socket = await WebSocketTransformer.upgrade(request, protocolSelector: (_) => subprotocol);
    final Connection connection;
    try {
      connection = await service.connect(
        TransportHandlers(
          frame: socket.add,
          closed: (reason) => unawaited(socket.close(reason.isEmpty ? null : 1000, reason)),
        ),
        Abort(),
      );
    } on StateError {
      return unawaited(socket.close()); // It refuses connections.
    }
    socket.listen((text) => connection.send(text as String), onDone: connection.close);
  }
}

Future<void> main(List<String> args) async {
  final service = await PairService.open(args.isEmpty ? 0 : int.parse(args.single));
  // Of a service that is made up, with a code that is plainly nobody's.
  stdout.writeln('PAIR ${service.link()}');
}
