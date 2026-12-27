/// The sentences of the faces in the field, of leaving a bot's page with changes, and of a folder that cannot be used.
/// They are apart from `pt_br.dart`, which has the words of the React app and no other. Names arrive isolated, but in a
/// label read aloud.
class ChannelEditorWords {
  const ChannelEditorWords();
  WhoAnswersWords get who => const WhoAnswersWords();
  LeavingWords get leaving => const LeavingWords();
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

/// Who leaves the page that edits a bot is asked about the changes.
class LeavingWords {
  const LeavingWords();
  String asks(int changes, String name) =>
      changes == 1 ? 'Salvar a mudança em $name?' : 'Salvar as $changes mudanças em $name?';
  String cannot(int changes) =>
      changes == 1 ? 'Esta mudança ainda não pode ser salva' : 'Estas mudanças ainda não podem ser salvas';
  String get face => 'Rosto';
  String get faceChanges => 'Rosto, mudou';
  String get folder => 'Pasta';

  /// A field that the owner left with nothing in it: of the name, and of what it does.
  String get noName => '(vazio)';
  String get noJob => '(vazia)';

  /// Of a value that this version of the app does not know.
  String get other => 'outro';
  String get folderNow => 'a pasta de agora';
  String fromTo(String from, String to) => 'de $from para $to';
  String get save => 'Salvar e sair';
  String get saveAndMove => 'Salvar e trocar a pasta';
  String get saveRest => 'Salvar o resto e sair';
  String get stay => 'Continuar editando';
  String get drop => 'Sair sem salvar';
  String nothingChanged(String name) => 'Nada mudou em $name.';

  /// `parts`: "pasta e modelo".
  String savedBut(String parts) => 'Salvo, menos: $parts.';
}
