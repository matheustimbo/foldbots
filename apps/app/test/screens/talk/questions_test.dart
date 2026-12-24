import 'package:app/screens/talk/filled.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

Question _asks({bool required = true, bool multiple = false, bool ownWords = true, List<String> options = const []}) =>
    Question(
      header: '',
      prompt: 'Which?',
      options: [for (final label in options) QuestionOption(label: label, description: '')],
      multiple: multiple,
      ownWords: ownWords,
      required_: required,
    );

BotRequest _request(List<Question> questions) => BotRequest(
  requestId: const BotRequestId('r'),
  botId: const BotId('b'),
  channelId: const ChannelId('c'),
  openedAt: const Timestamp('2026-12-24T09:00:00.000Z'),
  machine: 'machine',
  title: '',
  summary: const ClaimedSummary(''),
  reason: null,
  detail: Questions(questions: questions),
  approvals: const [],
  refusals: const [],
);

void main() {
  test('takes no blank for the owner\'s words, a next line included', () {
    final questions = [_asks()];
    expect(unanswered(questions, const [FilledQuestion(ownWords: ' \u0085')]), [0]);
    expect(repliesOf(questions, const [FilledQuestion(ownWords: ' \u0085')]).single.ownWords, isNull);
  });

  test('sends one reply for each question, in order, with what was not filled in empty', () {
    final replies = repliesOf(
      [_asks(), _asks(required: false)],
      const [
        FilledQuestion(chosen: ['bug'], ownWords: ' heic '),
      ],
    );
    expect([for (final r in replies) (r.chosen.join(), r.ownWords)], [('bug', 'heic'), ('', null)]);
  });

  test('only a question that must be answered is missing', () {
    expect(unanswered([_asks(), _asks(required: false)], const []), [0]);
  });

  test('a request that asks one thing sends its answer at once, and any other is a form', () {
    expect(onlyQuestion(_request([_asks()])), isNotNull);
    expect(onlyQuestion(_request([_asks(), _asks()])), isNull);
    expect(onlyQuestion(_request([_asks(required: false)])), isNull);
    expect(
      onlyQuestion(
        _request([
          _asks(multiple: true, options: ['a']),
        ]),
      ),
      isNull,
    );
    expect(onlyQuestion(_request([_asks(ownWords: false)])), isNull);
    expect(onlyQuestion(null), isNull);
  });
}
