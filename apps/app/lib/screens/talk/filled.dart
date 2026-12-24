import 'package:foldbots_client/foldbots_client.dart';

/// The contract's bound for the owner's words, in code points. A field counts UTF-16 units, which are never fewer.
const noteMax = 4000;

/// What the owner has filled in for one question.
final class FilledQuestion {
  const FilledQuestion({this.chosen = const [], this.ownWords = ''});

  /// Labels of the options chosen, in the order the question lists them.
  final List<String> chosen;
  final String ownWords;

  bool get isEmpty => chosen.isEmpty && isBlank(ownWords);
}

/// What the owner has filled in a letter and not sent, or sent and had refused.
final class Filled {
  const Filled({this.questions = const [], this.tried = false, this.note = '', this.noting = false});
  final List<FilledQuestion> questions;

  /// They tried to send it, so what is missing says so.
  final bool tried;

  /// The note of a refusal, sent or not.
  final String note;

  /// The owner writes it now, in the place of the answers.
  final bool noting;

  bool get isEmpty => isBlank(note) && questions.every((question) => question.isEmpty);

  Filled copyWith({List<FilledQuestion>? questions, bool? tried, String? note, bool? noting}) => Filled(
    questions: questions ?? this.questions,
    tried: tried ?? this.tried,
    note: note ?? this.note,
    noting: noting ?? this.noting,
  );
}

FilledQuestion filledAt(List<FilledQuestion> filled, int at) =>
    at < filled.length ? filled[at] : const FilledQuestion();

/// The places of the questions that must be answered and are not.
List<int> unanswered(List<Question> questions, List<FilledQuestion> filled) => [
  for (final (at, question) in questions.indexed)
    if (question.required_ && filledAt(filled, at).isEmpty) at,
];

/// One reply for each question, in order.
List<QuestionReply> repliesOf(List<Question> questions, List<FilledQuestion> filled) => [
  for (final at in Iterable<int>.generate(questions.length))
    if (filledAt(filled, at) case FilledQuestion(:final chosen, :final ownWords))
      QuestionReply(chosen: chosen, ownWords: isBlank(ownWords) ? null : ownWords.trim()),
];

/// The one question of a request that asks one thing: it is the letter's own question, and choosing an answer sends it.
/// Null for the others, whose answers are filled in and then sent. So is one that may stay without an answer: only a
/// form can send that.
Question? onlyQuestion(BotRequest? request) => switch (request?.detail) {
  Questions(questions: [final only])
      when !only.multiple && only.required_ && (only.options.isNotEmpty || only.ownWords) =>
    only,
  _ => null,
};
