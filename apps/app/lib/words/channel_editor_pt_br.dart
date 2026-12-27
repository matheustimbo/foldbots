/// The sentences of the faces in the field, of leaving a bot's page with changes, and of a folder that cannot be used.
/// They are apart from `pt_br.dart`, which has the words of the React app and no other. Names arrive isolated, but in a
/// label read aloud.
class ChannelEditorWords {
  const ChannelEditorWords();
  WhoAnswersWords get who => const WhoAnswersWords();
  LeavingWords get leaving => const LeavingWords();
  FolderWhyWords get folder => const FolderWhyWords();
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

  /// Another window of this device chose, and this one shows it only now.
  String get changedElsewhere => 'Nada foi enviado. Outra janela mudou quem responde aqui. Confira e envie de novo.';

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

/// Why a folder serves no bot, and what to do. The service has one reason for more than one cause: where it does, the
/// sentence says that the computer did not tell which.
class FolderWhyWords {
  const FolderWhyWords();
  String get aBot => 'Um bot';
  String taken(String bot) => '$bot já trabalha nesta pasta';

  /// The folder asked for is inside `folder`.
  String takenAbove(String bot, String folder) => '$bot já trabalha em “$folder”';
  String takenSays(String? bot) =>
      'Dois bots nos mesmos arquivos desfazem o trabalho um do outro. Escolha outra pasta${bot == null ? '' : ', ou peça isto a $bot'}.';

  /// The bot that moves is in it.
  String ownNow(String bot) => '$bot já está nesta pasta';
  String get ownNowSays => 'É a pasta de agora. Para trocar, escolha outra.';

  String holds(String bot) => '$bot trabalha dentro desta pasta';
  String holdsMany(int bots) => '$bots bots trabalham dentro desta pasta';
  String get holdsSome => '$aBot trabalha dentro desta pasta';
  String holdsSays(String bot, String folder) =>
      'A pasta de $bot é “$folder”. Quem ficasse aqui mexeria também no trabalho de $bot. $_openOrMake';
  String holdsManySay(String bots) => 'São $bots. Quem ficasse aqui mexeria também no trabalho deles. $_openOrMake';
  String get holdsSomeSays => 'Quem ficasse aqui mexeria também no trabalho dele. $_openOrMake';
  String holdsOwnSays(String folder) => 'A pasta de agora é “$folder”. $_openOrMake';
  String get _openOrMake => 'Abra uma pasta livre abaixo ou crie outra.';

  String inside(String folder) => 'Escolha uma pasta dentro de $folder';
  String topSays(String folder) =>
      '“$folder” guarda muita coisa sua de uma vez. Um bot trabalha em uma pasta só, para não mexer no resto. Abra uma abaixo ou crie outra.';
  String get insideSays =>
      'O computador não deixa um bot trabalhar aqui, só em uma pasta de dentro. Abra uma abaixo ou crie outra.';

  String get others => 'Outras pessoas podem mudar esta pasta';
  String get othersSay =>
      'Quem entra neste computador com outra conta pode trocar arquivos aqui, e o bot usaria esses arquivos sem saber. Escolha uma pasta que só você muda.';

  String get notAllowed => 'Esta pasta não pode ser de um bot';
  String get notAllowedSays =>
      'Ficam de fora as ocultas, as de programas, os atalhos para outro lugar e outras em que um erro estragaria mais do que o trabalho do bot. O computador não disse qual é o caso desta.';
  String get hiddenSays => 'Pastas ocultas ficam de fora. Um erro ali pode estragar mais do que o trabalho do bot.';
  String get noPathSays => 'Este não é o caminho de uma pasta que um bot possa usar. Confira se ele está certo.';

  /// `holder`: [within] or [atHome].
  String missing(String folder, String holder) => 'Não há uma pasta “$folder”$holder';
  String within(String folder) => ' em $folder';
  String get atHome => ' na sua pasta pessoal';
  String get missingMake => 'Confira se o nome está certo. Se ela ainda não existe, você pode criá-la agora.';
  String get missingMoved => 'Confira se o nome está certo. Ela pode ter mudado de lugar ou de nome.';

  String get closed => 'O computador não abriu esta pasta';
  String get closedSays => 'Ele não disse o motivo. Veja se ela abre aí no computador. Se abrir, tente de novo.';
  String get refused => 'O computador não aceitou esta pasta';
  String get refusedSays => 'Ele não disse o motivo. Escolha outra pasta.';

  String lookIn(String folder) => 'Ver outras em $folder';
  String get home => 'Voltar à sua pasta pessoal';
  String get again => 'Tentar de novo';

  /// The service refused the folder as the changes were saved: the bot is in it, in one inside it or in one around it.
  String usesNow(String bot, String folder) =>
      '$bot agora usa “$folder” ou uma pasta ligada a ela. Escolha outra pasta.';
  String notSaved({required bool more}) => 'Nada foi salvo ainda.${more ? ' As outras mudanças continuam aqui.' : ''}';
}
