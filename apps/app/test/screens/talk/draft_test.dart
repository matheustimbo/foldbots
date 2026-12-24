import 'package:app/screens/talk/draft.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

const _talk = ChannelId('talk');
const _rounds = AnswerTo(BotRequestId('rounds'), question: 'How many times?', bot: 'Vega');
const _delete = AnswerTo(BotRequestId('delete'), question: 'Do I delete it?', bot: 'Vega');

void main() {
  late Map<ChannelId, Draft> kept;
  late Set<BotRequestId> answered;
  late Destination offered;
  TalkDraft open() => TalkDraft(kept, _talk, offered: () => offered, answered: answered.contains);

  setUp(() {
    kept = {};
    answered = {};
    offered = const ToTalk();
  });

  test('a message stays a message when a request arrives while it is written', () {
    final draft = open()..write('Wait');
    offered = _rounds;
    expect(draft.to, const ToTalk());
  });

  test('an answer stays with its question when another question arrives while it is written', () {
    offered = _rounds;
    final draft = open()..write('Three');
    offered = const ToTalk();
    expect(draft.to, _rounds);
  });

  test('a text goes where it went when the owner came to the empty field', () {
    offered = _rounds;
    final draft = open()..enter();
    offered = const ToTalk();
    expect(draft.to, _rounds);
    expect(draft.isSettled, isTrue);
  });

  test('a field the owner left empty goes where it is offered next', () {
    offered = _rounds;
    final draft = open()
      ..enter()
      ..leave();
    offered = const ToTalk();
    expect(draft.to, const ToTalk());
    expect(draft.isSettled, isFalse);
  });

  test('a text left for later comes back with where it was going', () {
    open().write('Close the repeated ones');
    offered = _rounds;
    final again = open();
    expect((again.text, again.to), ('Close the repeated ones', const ToTalk()));
  });

  test('keeps the request the owner chose when they leave with nothing written', () {
    open().point(_delete);
    expect(open().to, _delete);
  });

  test('a question answered some other way holds an empty field no more, and holds a text', () {
    final draft = open()..point(_rounds);
    answered.add(_rounds.requestId);
    expect(draft.to, const ToTalk());
    final written = open()
      ..point(_delete)
      ..write('Yes');
    answered.add(_delete.requestId);
    expect(written.to, _delete);
  });

  test('what is written after an answer went is a message, and nothing is kept', () {
    offered = _rounds;
    final draft = open()
      ..write('Three')
      ..sent();
    expect((draft.text, draft.to), ('', const ToTalk()));
    expect(kept, isEmpty);
  });

  test('a text that was erased is not kept', () {
    open()
      ..write('Hi')
      ..write('');
    expect(kept, isEmpty);
  });
}
