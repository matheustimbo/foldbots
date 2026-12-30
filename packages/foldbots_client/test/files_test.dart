// The files that bots show: which are read, what stays on screen, and how their bytes come.
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

import 'support/clock.dart';
import 'support/door.dart';
import 'support/scenario.dart';
import 'support/service.dart';

const _ada = ChannelId('c-ada');
const _text = 'Here: a red dot';

MessageFile _dot({FileState? state}) =>
    aPicture('f1', of: _text, words: 'a red dot', state: state);

Message _shows(String id, {int? files = 1}) =>
    aMessage(id, channel: 'c-ada', bot: 'ada', text: _text, fileCount: files);

FakeClient _client(List<Message> messages) => FakeClient(
  aState(
    bots: [aBot('ada')],
    channels: [
      aChannel('c-ada', bots: ['ada']),
    ],
    messages: messages,
  ),
);

/// What a client shows of the files of a message.
List<FileState> _states(FakeClient client, String id) => [
  for (final file in client.slices.files(MessageId(id)).value) file.state,
];

void _answer(
  FakeClient client,
  ReadMessageFiles read,
  List<MessageFile> files,
) => client.reply(
  client.sentCommands.firstWhere((e) => e.command == read).commandId,
  MessageFilesRead(
    channelId: read.channelId,
    messageId: read.messageId,
    position: BigInt.one,
    files: files,
  ),
);

void main() {
  test('an image can be sent without a caption and survives a busy retry', () {
    final client = _client([]);
    final image = AttachmentRef(
      attachmentId: const AttachmentId('image'),
      mediaType: 'image/png',
      sizeBytes: BigInt.one,
      sha256: '0' * 64,
    );
    final id = client.postMessage(_ada, '', attachments: [image]).single;
    expect(client.commandsOf<PostMessage>().single.attachments, [image]);
    client.reject(id, CommandRejectionKnown.busy);
    client.retry(id);
    expect(client.commandsOf<PostMessage>().last.attachments, [image]);
  });
  group('the files of messages', () {
    test(
      'are read for the conversation on screen, the newest first and a few at '
      'a time, and once',
      () {
        final client = _client([
          for (var i = 1; i <= 6; i++) _shows('m$i'),
          _shows('m7', files: null),
        ]);
        expect(client.commandsOf<ReadMessageFiles>(), isEmpty);
        client.show(_ada);
        List<String> asked() => [
          for (final c in client.commandsOf<ReadMessageFiles>())
            c.messageId.value,
        ];
        expect(asked(), ['m6', 'm5', 'm4', 'm3']);
        final reads = client.commandsOf<ReadMessageFiles>();
        _answer(client, reads.first, [_dot()]);
        expect(_states(client, 'm6'), [FileStateKnown.ready]);
        expect(asked(), ['m6', 'm5', 'm4', 'm3', 'm2']);
        // One that is refused is not asked for again.
        client.reject(
          client.sentCommands[1].commandId,
          CommandRejectionKnown.notFound,
        );
        client.show(_ada);
        expect(asked(), ['m6', 'm5', 'm4', 'm3', 'm2', 'm1']);
        expect(_states(client, 'm5'), isEmpty);
      },
    );

    test(
      'that an event brings are read no more, and wake the message alone',
      () {
        final client = _client([
          _shows('m1', files: null),
          _shows('m2', files: null),
        ]);
        var woken = 0;
        client.slices.files(const MessageId('m2')).addListener(() => woken++);
        client.show(_ada);
        void changed(String id, FileState state) => client.event(
          MessageFilesChanged(
            channelId: _ada,
            messageId: MessageId(id),
            files: [_dot(state: state)],
          ),
        );
        changed('m1', FileStateKnown.coming);
        changed('m1', FileStateKnown.ready);
        expect(woken, 0);
        expect(_states(client, 'm1'), [FileStateKnown.ready]);
        expect(client.state.histories[_ada]!.messages.first.fileCount, 1);
        expect(client.commandsOf<ReadMessageFiles>(), isEmpty);
        // Of a message that is not here, nothing is kept.
        changed('m9', FileStateKnown.ready);
        expect(_states(client, 'm9'), isEmpty);
      },
    );

    test('stay as the rest of the message changes', () {
      final client = _client([
        aMessage(
          'm1',
          channel: 'c-ada',
          bot: 'ada',
          text: _text,
          state: MessageStateKnown.writing,
          fileCount: 1,
        ),
      ]);
      client.event(
        MessageFinished(
          channelId: _ada,
          messageId: const MessageId('m1'),
          length: codePoints(_text),
        ),
      );
      final message = client.state.histories[_ada]!.messages.single;
      expect(message.state, MessageStateKnown.complete);
      expect(message.fileCount, 1);
    });
  });

  group('the bytes of a file', () {
    const id = FileId('f1');
    final bytes = Uint8List.fromList([1, 2, 3]);

    Future<(FoldClient, FakeDevice, Clock)> open({
      bool isBrowser = false,
      FakeDoor? door,
    }) async {
      final device = FakeDevice(
        door ?? FakeDoor(),
        isIn: true,
        isBrowser: isBrowser,
      );
      final clock = Clock();
      final client = FoldClient(
        FakeService(awaySpace()),
        setTimer: clock.setTimer,
        now: clock.now,
        entry: EntryOptions(
          door: device,
          credential: await DeviceCredential.open(
            device.store,
            FakeDevice.address,
          ),
          name: 'Phone',
        ),
      );
      addTearDown(client.stop);
      return (client, device, clock);
    }

    test(
      'are asked for with the credential of this device, and once',
      () async {
        final (client, device, _) = await open();
        device.files[id] = bytes;
        expect(client.fileHere(id), isNull);
        expect(await Future.wait([client.file(id), client.file(id)]), [
          bytes,
          bytes,
        ]);
        expect(await client.file(id), bytes);
        expect(client.fileHere(id), bytes);
        final asked = device.filesAsked.single;
        expect(asked.request.key, device.key);
        expect(asked.token, isNotNull);
      },
    );

    test('of a picture of the owner go with the credential of this device, and '
        'are here for its message', () async {
      final door = FakeDoor();
      final (client, device, _) = await open(door: door);
      final ref = AttachmentRef(
        attachmentId: const AttachmentId('file_1'),
        mediaType: 'image/jpeg',
        sizeBytes: BigInt.from(bytes.length),
        sha256: '0' * 64,
      );
      door.answersOnly((status: 200, body: jsonEncode(ref.toJson())));
      final sent = await client.upload(bytes);
      expect(sent.attachmentId, ref.attachmentId);
      final asked = device.asked.last;
      expect(asked.path, DoorPath.upload);
      expect(asked.token, isNotNull);
      expect(jsonDecode(asked.body), {
        'key': device.key.value,
        'bytes': 'AQID',
      });
      expect(client.fileHere(const FileId('file_1')), bytes);
      expect(device.filesAsked, isEmpty);
    });

    test('of a picture that does not go say so, whatever the reason', () async {
      final door = FakeDoor();
      final (client, device, _) = await open(door: door);
      for (final answer in [
        null,
        (status: 503, body: ''),
        (status: 507, body: ''),
        (status: 200, body: '{}'),
      ]) {
        door.answersOnly(answer);
        await expectLater(client.upload(bytes), throwsA(FileTrouble.notNow));
      }
      final before = device.asked.length;
      final large = Uint8List(uploadBytesMax + 1);
      await expectLater(client.upload(large), throwsA(FileTrouble.notNow));
      expect(device.asked, hasLength(before));
    });

    test(
      'are asked for again when the service is busy, with longer waits',
      () async {
        final (client, device, clock) = await open();
        device
          ..files[id] = bytes
          ..fileAnswers.addAll([503, 503]);
        final got = client.file(id);
        await clock.advance(1000);
        expect(device.filesAsked, hasLength(2));
        await clock.advance(1999);
        expect(device.filesAsked, hasLength(2));
        await clock.advance(1);
        expect(await got, bytes);
      },
    );

    test('say what became of them: gone, or not now', () async {
      final (client, device, clock) = await open();
      await expectLater(client.file(id), throwsA(FileTrouble.gone));
      expect(device.filesAsked, hasLength(1));
      device.fileAnswers.add(401);
      await expectLater(client.file(id), throwsA(FileTrouble.notNow));
      device.fileAnswers.addAll(List.filled(fileTries, 503));
      final failed = expectLater(client.file(id), throwsA(FileTrouble.notNow));
      await clock.advance(60000);
      await failed;
      expect(device.filesAsked, hasLength(2 + fileTries));
      // The owner asks again, and it is there now.
      device.files[id] = bytes;
      expect(await client.file(id), bytes);
    });

    test('are kept up to a bound, and not after the client stopped', () async {
      final (client, device, _) = await open();
      const each = 9 * 1024 * 1024;
      final ids = [for (var i = 0; i < 8; i++) FileId('f$i')];
      for (final id in ids) {
        device.files[id] = Uint8List(each);
        await client.file(id);
      }
      final here = [for (final id in ids) client.fileHere(id) != null];
      expect(here, [false, ...List.filled(7, true)]);
      client.stop();
      expect(client.fileHere(ids.last), isNull);
    });

    test('are given up when the client stops', () async {
      final (client, device, _) = await open();
      device.fileAnswers.addAll(List.filled(fileTries, 503));
      final failed = expectLater(client.file(id), throwsA(FileTrouble.notNow));
      await Future<void>.delayed(Duration.zero);
      client.stop();
      await failed;
      expect(device.filesAsked, hasLength(1));
    });
  });
}
