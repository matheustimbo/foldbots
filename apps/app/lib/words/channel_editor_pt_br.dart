/// The sentences of the faces in the field, of leaving a bot's page with changes, and of a folder that cannot be used.
/// They are apart from `pt_br.dart`, which has the words of the React app and no other. Names arrive isolated, but in a
/// label read aloud.
class ChannelEditorWords {
  const ChannelEditorWords();
  WhoAnswersWords get who => const WhoAnswersWords();
}

const channelEditorWords = ChannelEditorWords();

class WhoAnswersWords {
  const WhoAnswersWords();
  String get all => 'Todos respondem';
  String only(String names) => 'Só $names';
  String oneDoesNot(String name) => '$name não responde';
  String othersDoNot(int count) => 'Os outros $count não respondem';
  String get choose => 'Escolher quem responde';
  String get backToAll => 'Voltar para todos';

  /// Over what the owner sent.
  String sentTo(String names) => 'Para $names';

  /// Of a bot that is no longer known here.
  String get gone => 'um bot que saiu';

  /// Everyone whom the owner chose left the channel.
  String get noneLeft => 'Quem você escolheu saiu do canal';
  String get noneLeftSays => 'Escolha outros ou volte para todos';
  String get notSent =>
      'Nada foi enviado. Quem você escolheu saiu do canal. Escolha quem responde ou volte para todos.';

  /// "Pipa", "Pipa e Tomé", "Pipa, Tomé e Íris".
  String listed(List<String> names) => switch (names) {
    [] => '',
    [final one] => one,
    [...final first, final last] => '${first.join(', ')} e $last',
  };

  /// As [listed], with no more than [most] by name: "Pipa, Tomé e mais 2".
  String some(List<String> names, int most) =>
      names.length <= most ? listed(names) : '${names.take(most).join(', ')} e mais ${names.length - most}';
}
