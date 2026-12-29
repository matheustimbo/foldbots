import 'package:foldbots_client/foldbots_client.dart';

String _plural(int n, String one, String other) => n == 1 ? one : other;
String _count(int n, String one, String other) => '$n ${_plural(n, one, other)}';

/// The link of the first device comes from the computer.
const _noneIn = 'Se nenhum entrou ainda, use o comando no computador.';

/// Why this device is out, and the way in. `otherwise` goes under the steps of `way`: with no device
/// in, there is another.
typedef EntryRefusedWords = ({String head, String says, String hint, String? way, String? otherwise});

/// Every string the app shows, word for word what `apps/web/src/i18n/pt-BR.ts` says;
/// `test/words_test.dart` compares the two. Another language is another set of these classes,
/// `class EnWords implements Words`, and `t` in `words.dart` picks one. A name passed into a visible
/// sentence arrives isolated (`isolate` in `text/isolate.dart`); one passed into a label read aloud
/// arrives as is.
///
/// A record keyed by an open enum of the contract is a method with a `switch`: a value the contract
/// gains does not compile until it has its words.
class Words {
  const Words();
  String get locale => 'pt-BR';
  AppWords get app => const AppWords();

  /// What the page says of this device instead of the space: the head of the card, its sentence, what
  /// comes under it, and before the way to a new link.
  EntryWords get entry => const EntryWords();

  /// A press on what had only just come, or moved, did nothing.
  String get early => 'A tela acabou de mudar. Os botões voltam em um segundo.';
  SettingsWords get settings => const SettingsWords();

  /// Names arrive isolated.
  DevicesWords get devices => const DevicesWords();

  /// The link for another device.
  LinkWords get link => const LinkWords();

  /// A device that came in, until the owner says that they know it.
  NewcomerWords get newcomer => const NewcomerWords();

  /// Updating FoldBots. A date is "23 de dezembro", and a device's name arrives isolated.
  UpdateWords get update => const UpdateWords();
  CopyWords get copy => const CopyWords();

  /// What this device calls itself in the list of devices, at most 40 characters.
  DeviceWords get device => const DeviceWords();
  TimeWords get time => const TimeWords();
  NamesWords get names => const NamesWords();
  PlacesWords get places => const PlacesWords();

  /// The plus button, and what it opens.
  CreateWords get create => const CreateWords();

  /// A bot the owner makes. A `name` arrives isolated, and is absent while there is none or it is too
  /// long for a sentence.
  NewBotWords get newBot => const NewBotWords();
  FaceWords get face => const FaceWords();

  /// How a bot works.
  WorkWords get work => const WorkWords();
  FoldersWords get folders => const FoldersWords();

  /// A device put a bot in a folder that already existed.
  FolderNoticeWords get folderNotice => const FolderNoticeWords();
  HomeWords get home => const HomeWords();
  ThemeWords get theme => const ThemeWords();

  /// Beside the list, with no conversation open. `names` arrive isolated.
  EmptyWords get empty => const EmptyWords();
  AwayWords get away => const AwayWords();
  String activity(BotActivityKnown of) => switch (of) {
    .idle => 'Livre',
    .thinking => 'Pensando',
    .working => 'Trabalhando',
    .writing => 'Escrevendo',
    .awaitingApproval => 'Espera sua resposta',
    .asking => 'Espera sua resposta',
    .done => 'Terminou',
    .paused => 'Em pausa',
    .error => 'Parou',
    .rateLimited => 'Na fila',
  };

  /// An activity this build cannot name.
  String get unknownActivity => 'Em atividade';
  ConversationWords get conversation => const ConversationWords();
  ChannelWords get channel => const ChannelWords();
  RequestWords get request => const RequestWords();

  /// What cannot be taken back asks for a second press, in the place of the first.
  ConfirmWords get confirm => const ConfirmWords();

  /// Why a press did nothing, over the top of the conversation.
  RefusedWords get refused => const RefusedWords();

  /// The head of a letter that no longer waits.
  EndedWords get ended => const EndedWords();

  /// A bot that stopped and asks nothing.
  StoppedWords get stopped => const StoppedWords();
  String refusal(CommandRejectionKnown of) => switch (of) {
    .unknownCommand => 'O serviço não conhece essa ação.',
    .unsupportedVersion => 'Esta versão do FoldBots ficou antiga para o serviço.',
    .helloFirst => 'A conexão com o serviço ainda não estava pronta.',
    .notFound => 'O serviço não encontrou o destino.',
    .notOffered => 'Esse pedido não aceita essa resposta.',
    .requestEnded => 'O pedido já tinha terminado.',
    .notShown => 'O serviço precisa que você leia o pedido de novo antes de aprovar.',
    .idReused => 'O serviço confundiu essa ação com outra.',
    .invalid => 'O serviço não aceitou o conteúdo.',
    .busy => 'O serviço está ocupado agora.',
    .spaceFull => 'O espaço está cheio. Tente de novo quando houver lugar.',
    .tooManyDevices => 'Já há 32 aparelhos autorizados. Remova um para autorizar outro.',
    .nameTaken => 'Esse nome já está em uso. Escolha outro.',
    .folderRefused => 'Essa pasta não serve para um bot. Escolha outra.',
    .computerUnreachable => 'O computador não respondeu.',
    .computerFull => 'O computador não aguenta mais um bot agora.',
    .botWorking => 'O bot está trabalhando. Espere ele parar.',
    .loginMayNotPublish => 'Um bot que usa o seu login não pode publicar sozinho.',
    .madeInFile => 'Esse bot foi escrito num arquivo do computador e só muda lá.',
    .tooMany => 'Você chegou ao limite.',
    .waitingFull => 'Já há mensagens demais esperando esse bot.',
    .noticesFull => 'Há avisos demais esperando. Dispense alguns antes.',
    .spaceNotEmpty => 'Só depois de remover os bots e os canais.',
    .offerGone => 'Essa atualização não está mais disponível. Procure de novo.',
    .updateOpen => 'O FoldBots já está se atualizando.',
    .updateChanging => 'A troca de versão já começou e não dá mais para cancelar.',
    .needsComputer => 'Essa atualização só pode ser feita no computador.',
    .taskNotFound => 'Essa tarefa não existe mais.',
    .taskEnded => 'Essa tarefa já terminou.',
    .routineNotFound => 'Essa rotina não existe mais.',
    .routineChangedMeanwhile => 'Essa rotina mudou em outro aparelho. Veja como ela ficou antes de salvar.',
    .routineRunOpen => 'Essa rotina já está rodando ou esperando a vez.',
    .tooManyRoutines => 'Você chegou ao limite de rotinas.',
    .unknownZone => 'O serviço não conhece esse fuso horário.',
    .noDays => 'Escolha pelo menos um dia.',
    .botNotInChannel => 'O bot não está nessa conversa, ou ela não existe mais.',
  };
  String get refusalUndecodable => 'O serviço não conseguiu ler o que foi enviado.';
  String get refusalUnknownReply => 'O serviço respondeu algo que esta versão não conhece.';

  /// A reason this build does not know.
  String get unknownRefusal => 'O serviço recusou por um motivo que esta versão não conhece.';
  BotWords get bot => const BotWords();

  /// Who the owner talks to, on a page of its own.
  ProfileWords get profile => const ProfileWords();

  /// The page that edits a bot. A `name` arrives isolated.
  EditBotWords get editBot => const EditBotWords();

  /// The menu of a bot's row.
  RowMenuWords get rowMenu => const RowMenuWords();

  /// Over the field of a bot that takes no message now.
  HeldWords get held => const HeldWords();

  /// `day`: "hoje", "em 5 nov".
  RemovedBotWords get removedBot => const RemovedBotWords();

  /// The folder of a bot was deleted, moved, or given another name.
  NoFolderWords get noFolder => const NoFolderWords();

  /// A bot that gave no sign since the owner wrote.
  SilentWords get silent => const SilentWords();

  /// On the page about a folder of the owner's.
  PauseThemWords get pauseThem => const PauseThemWords();

  /// The page of a channel. A channel's name arrives with its mark, isolated; the names of bots arrive
  /// isolated.
  ChannelPageWords get channelPage => const ChannelPageWords();
}

class AppWords {
  const AppWords();
  String get connecting => 'Conectando ao FoldBots…';
  String get reconnecting => 'Sem conexão. Tentando de novo…';
  String get tooManyConnections =>
      'O serviço já tem todas as conexões que aceita. Feche outra aba do FoldBots. Tentando de novo…';

  /// Before the owner tries: what stopped, what to do, and that it takes no message.
  String get spaceFull =>
      'O espaço está cheio. Nem as suas mensagens nem as dos bots entram até haver lugar. Para abrir lugar, aumente o limite de armazenamento na configuração do serviço e inicie o serviço de novo. Você ainda pode ler e responder aos pedidos.';
  String get outdated => 'Esta versão do FoldBots ficou antiga para o serviço. Recarregue a página para usar a nova.';
  String get reload => 'Recarregar';
  String get noAddress => 'Esta instalação não diz onde está o serviço do FoldBots.';
}

class EntryWords {
  const EntryWords();
  String get app => 'FoldBots';
  EntryNamingWords get naming => const EntryNamingWords();
  String paired(String name) => 'Pronto. Este aparelho entrou como $name.';
  EntryAlreadyInWords get alreadyIn => const EntryAlreadyInWords();
  EntryNoContactWords get noContact => const EntryNoContactWords();
  EntryRefusedWords refused(EntryRefusalKnown of) => switch (of) {
    .notPaired => (
      head: 'Primeira vez aqui',
      says: 'Este aparelho ainda não entrou.',
      hint: 'Para entrar, ele precisa de um link feito em um aparelho que já está dentro.',
      way: 'No outro aparelho, abra o FoldBots e toque em',
      otherwise: null,
    ),
    // The service no longer knows it: it forgets the links when it stops.
    .linkUnknown => (
      head: 'Link encerrado',
      says: 'Este link não vale mais.',
      hint: 'Cada link vale por 5 minutos.',
      way: 'Faça outro em um aparelho que já entrou.',
      otherwise: _noneIn,
    ),
    .linkUsed => (
      head: 'Link já usado',
      says: 'Outro aparelho já entrou com este link.',
      hint: 'Cada link serve para um aparelho só. Se não foi você, abra Aparelhos e remova o que não reconhecer.',
      way: 'Para este entrar, faça outro link em um aparelho que já entrou.',
      otherwise: 'Se nenhum dos seus entrou ainda, use o comando no computador.',
    ),
    // Its time ran out, or it was cancelled or replaced: the service does not say which.
    .linkExpired => (
      head: 'Link encerrado',
      says: 'Este link não vale mais.',
      hint: 'Cada link vale por 5 minutos.',
      way: 'Faça outro em um aparelho que já entrou.',
      otherwise: _noneIn,
    ),
    .tooManyDevices => (
      head: 'Sem lugar',
      says: 'Já são 32 aparelhos, o máximo.',
      hint: 'Em um aparelho que já entrou, abra Aparelhos e remova um que você não usa mais. Depois tente aqui.',
      way: null,
      otherwise: null,
    ),
    .tooManyAttempts => (
      head: 'Um minuto de pausa',
      says: 'Foram muitas tentativas seguidas.',
      hint: 'Espere o minuto acabar e tente de novo com o mesmo link.',
      way: null,
      otherwise: null,
    ),
    .invalid => (
      head: 'Não deu para entrar',
      says: 'O serviço não entendeu o pedido deste aparelho.',
      hint: 'Recarregue a página e abra um link novo.',
      way: 'Faça outro em um aparelho que já entrou.',
      otherwise: _noneIn,
    ),
    // While another device was in. `removed` has the other cases.
    .deviceRemoved => (
      head: 'Aparelho removido',
      says: 'Este aparelho foi removido.',
      hint: 'As conversas saíram daqui e continuam nos outros aparelhos.',
      way: 'Para voltar, faça um link em um aparelho que já entrou',
      otherwise: null,
    ),
    .deviceExpired => (
      head: 'Muito tempo sem uso',
      says: 'Este aparelho ficou 90 dias parado.',
      hint: 'Por segurança, ele precisa entrar de novo.',
      way: 'Se outro aparelho ainda está dentro, faça um link nele',
      otherwise: null,
    ),
  };

  /// What the page itself sees is not a whole code.
  EntryRefusedWords get refusedLinkCut => (
    head: 'Link incompleto',
    says: 'Este link não está inteiro.',
    hint: 'Copie o link de novo, do começo ao fim, e abra aqui.',
    way: 'Se não der, faça outro em um aparelho que já entrou.',
    otherwise: _noneIn,
  );
  EntryRefusedWords get refusedNotKept => (
    head: 'Não deu para entrar',
    says: 'Este navegador não guardou o que identifica este aparelho.',
    hint: 'Sem isso ele não entra. Se a janela é anônima, use uma comum. Se não é, permita que este endereço guarde dados. Depois recarregue a página, ou abra de novo o link.',
    way: null,
    otherwise: null,
  );

  /// Of a removed device: where the conversations are, and the way back when no other device was in, or
  /// when that is not known.
  EntryRemovedWords get removed => const EntryRemovedWords();

  /// After one of these, when the page held something.
  String get lostText => 'A mensagem que você ainda não tinha enviado se perdeu.';
  String get tryAgain => 'Tentar de novo';

  /// `left`: "0:42".
  String tryAgainIn(String left) => 'Tentar de novo em $left';
  EntryCommandWords get command => const EntryCommandWords();
}

class EntryNamingWords {
  const EntryNamingWords();
  String get head => 'Link para entrar';
  String get says => 'Que nome este aparelho vai ter?';
  String get hint => 'Com ele, você reconhece este aparelho na lista.';
  String get field => 'Nome deste aparelho';
  String get missing => 'Escreva um nome para continuar.';
  String get enter => 'Entrar';
  String get entering => 'Entrando';
}

class EntryAlreadyInWords {
  const EntryAlreadyInWords();
  String get head => 'Tudo certo';
  String get says => 'Este aparelho já estava dentro.';
  String get goOn => 'Abrir o FoldBots';
}

class EntryNoContactWords {
  const EntryNoContactWords();
  String get head => 'Sem contato';
  String get trying => 'Tentando';
  String get says => 'O computador do FoldBots não respondeu.';
  String get hint => 'Veja se ele está ligado e se o Tailscale está ativo neste aparelho.';
  String get tryNow => 'Tentar agora';
}

class EntryRemovedWords {
  const EntryRemovedWords();
  String get hint => 'As conversas continuam guardadas no computador do FoldBots.';
  String get alone => 'Para voltar, rode este comando no computador onde o FoldBots está instalado.';
  String get perhaps => 'Se outro aparelho ainda está dentro, faça um link nele';
}

class EntryCommandWords {
  const EntryCommandWords();
  String get nobodyIn => 'Nenhum aparelho entrou ainda?';
  String get nobodyNear => 'Nenhum aparelho por perto?';
  String get hint =>
      'No computador onde o FoldBots está instalado, rode este comando. Ele mostra um link e um código para este aparelho.';

  /// Where `docs/install.md` puts the program: no shell finds it by its name alone.
  String get line => '~/.foldbots/foldbots-central pair';
  String get copied => 'Comando copiado';
}

class SettingsWords {
  const SettingsWords();
  String get title => 'Ajustes';
  String get devices => 'Aparelhos';

  /// What the row of the devices says under its name.
  String canOpen(int n) => '$n ${_plural(n, 'pode', 'podem')} abrir o FoldBots';
  String get look => 'Aparência';
  String get choose => 'Escolha um ajuste na lista.';
}

class DevicesWords {
  const DevicesWords();
  String get title => 'Aparelhos';
  String get unnamed => 'Aparelho sem nome';
  String get onlyThis => 'Só este pode abrir o FoldBots';
  String get addAnother => 'Adicione outro para usar o FoldBots nele também.';
  String get order => 'Ordem dos aparelhos';
  String get byUse => 'Usados há pouco';
  String get byAuthor => 'Quem deixou entrar';
  String get list => 'Aparelhos que podem abrir o FoldBots';
  String get others => 'Os outros';
  String get thisOne => 'Este aparelho';
  String get fresh => 'Novo';
  String get leaving => 'Vai sair';
  String get inUse => 'em\u00a0uso\u00a0agora';
  String seen(String when) => 'visto ${when.replaceFirst(', ', ' ')}'.replaceAll(' ', '\u00a0');

  /// `when`: "em 5 nov" or "hoje, 10:26".
  String cameIn(String when) => 'Entrou $when';
  String by(String author, String day) => 'Por $author, $day';

  /// Read aloud after `cameIn`, where a line on screen says it.
  String alsoBy(String author) => ', por $author';

  /// In place of `by`, when its author was removed.
  String byRemoved(String day) => 'Entrou por um aparelho removido, $day';
  String get author => 'Quem deixou entrar';
  String get noAuthor => 'Nenhum dos atuais';
  String get removedAuthor => 'Um aparelho removido';
  String get letIn => 'Deixou entrar';
  String get added => 'Entrou';
  String get lastSeen => 'Visto por último';
  DevicesEffectWords get effect => const DevicesEffectWords();
  String get remove => 'Remover';
  String get confirm => 'Confirmar: remover';
  String get tryAgain => 'Tentar de novo: remover';

  /// After one of these three, on the device in the owner's hand.
  String get thisToo => 'este aparelho';
  String get confirmShort => 'Confirmar';
  String get cancel => 'Cancelar';
  String get removing => 'Removendo';

  /// Read aloud after the first press.
  String get again => 'Toque de novo no mesmo botão para confirmar.';
  String nothingRemoved(String why) => 'Nada foi removido. $why';
  String get noAnswer => 'O computador do FoldBots não respondeu.';
  String left(String name) => '$name saiu.';
  String leftWithNobody(String name) => '$name saiu. Ninguém mais entrou por quem você removeu.';
  DevicesAfterWords get after => const DevicesAfterWords();
  String get add => 'Adicionar aparelho';

  /// Before the time left, in a box of its own.
  String get seeLink => 'Ver o link aberto,';
  String get back => 'Voltar aos ajustes';
}

class DevicesEffectWords {
  const DevicesEffectWords();
  String get thisOne => 'Você sai do FoldBots neste aparelho, na hora. Para voltar, ele vai precisar de um link novo.';
  String get lastOne => 'É o único aparelho dentro. Se ele sair, a volta é só com o comando no computador.';
  String get other => 'O acesso acaba na hora.';
  String leaves(int n, String first) => n == 1
      ? '$first entrou por ele e continua dentro. Em seguida, você decide se fica.'
      : 'Os $n que entraram por ele continuam dentro. Em seguida, você decide um por um.';
  String get andThisOne => 'Este aparelho também continua.';
  String get onlyThisOne => 'Este aparelho entrou por ele e continua dentro.';
}

class DevicesAfterWords {
  const DevicesAfterWords();
  String head(int n, String first) => (n == 1 ? '$first saiu' : '$n aparelhos saíram');

  /// `author`: the one that left, or null when they are more.
  String cameBy(int n, String? author) =>
      '${_count(n, 'aparelho entrou', 'aparelhos entraram')} por ${author ?? 'quem você removeu'}.';
  String hint(int n) => _plural(
    n,
    'Ele continua dentro. Remova se você não reconhecer.',
    'Eles continuam dentro. Remova os que você não reconhecer.',
  );
  String keep(int n) => (n == 1 ? 'Manter' : 'Manter os $n');
}

class LinkWords {
  const LinkWords();
  String get title => 'Adicionar aparelho';
  String get back => 'Voltar aos aparelhos';
  String get head => 'Link para um aparelho';

  /// Before the time left, in a box of its own.
  String get lasts => 'Vale por';
  String get lastMinute => 'Falta um minuto para o link vencer.';
  String get making => 'Fazendo o link';
  String get point => 'Aponte a câmera do outro aparelho para o código.';
  String get code => 'Código com o link para o outro aparelho';
  String get then => 'Ela abre um link. Nele, dê um nome ao aparelho e toque em Entrar.';
  String get network => 'O outro aparelho precisa estar com o Tailscale ativo.';

  /// The service has no address that another device reaches.
  LinkHereOnlyWords get hereOnly => const LinkHereOnlyWords();
  String get or => 'Ou abra o link no outro aparelho';

  /// The link is too long for a code.
  String get noCode => 'Abra o link no outro aparelho.';
  String get once => 'Serve para um aparelho só. Quem abrir entra, então não mande para outra pessoa.';
  String get copied => 'Link copiado. Abra no outro aparelho.';
  String get end => 'Cancelar o link';
  String get ended => 'Link cancelado';
  String notEnded(String why) => 'O link não foi cancelado. $why';
  String get another => 'Fazer outro link';
  String get leave => 'Deixar como está';
  String get seeDevices => 'Ver os aparelhos';
  String get tryAgain => 'Tentar de novo';
  LinkUsedWords get used => const LinkUsedWords();
  LinkExpiredWords get expired => const LinkExpiredWords();
  LinkReplacedWords get replaced => const LinkReplacedWords();
  LinkOverWords get over => const LinkOverWords();
  LinkFullWords get full => const LinkFullWords();
  LinkFailedWords get failed => const LinkFailedWords();
}

class LinkHereOnlyWords {
  const LinkHereOnlyWords();
  String get says => 'Este endereço só abre neste computador.';
  String get hint => 'Para outro aparelho entrar, o FoldBots precisa de um endereço na sua rede.';
}

class LinkUsedWords {
  const LinkUsedWords();
  String get head => 'Link usado';
  String get now => 'agora';
  String says(String name) => '$name entrou.';
  String saysAgain(String name) => '$name entrou de novo.';
  String get someone => 'O outro aparelho';
  String get hint => 'Já pode abrir o FoldBots e ver as conversas.';
}

class LinkExpiredWords {
  const LinkExpiredWords();
  String get head => 'Link vencido';
  String get says => 'O link venceu.';
  String get nobody => 'Ninguém entrou com ele. Faça outro quando estiver com o aparelho na mão.';

  /// The service did not say yet whether someone did.
  String get hint => 'Faça outro quando estiver com o aparelho na mão.';
}

class LinkReplacedWords {
  const LinkReplacedWords();
  String get head => 'Link trocado';
  String get says => 'Este link não vale mais.';
  String get hint =>
      'Um link mais novo foi feito em outro lugar, e só um vale por vez. Se você fizer outro aqui, o de lá para de valer.';
}

class LinkOverWords {
  const LinkOverWords();
  String get head => 'Link encerrado';
  String get says => 'Este link não vale mais.';
  String get hint => 'Se um aparelho entrou com ele, está na lista.';
}

class LinkFullWords {
  const LinkFullWords();
  String get head => 'Sem lugar';
  String get says => 'Já são 32 aparelhos, o máximo.';
  String get hint => 'Remova um que você não usa mais para dar lugar a outro.';
}

class LinkFailedWords {
  const LinkFailedWords();
  String get head => 'Sem contato';
  String get says => 'Não deu para fazer o link.';
  String get hint => 'O computador do FoldBots não respondeu. Veja se ele está ligado.';
  String get refused => 'Link não feito';
}

class NewcomerWords {
  const NewcomerWords();
  String get label => 'Aparelho novo';
  String says(String name) => '$name entrou';
  String oneOf(int n) => '1 de $n.';

  /// `when`: "Às 10:26".
  String by(String when, String author) => '$when, por $author';
  String get mine => 'Fui eu';
  String get notMine => 'Não fui eu';
}

class UpdateWords {
  const UpdateWords();
  String get title => 'Atualização';
  String version(String date) => 'Versão de $date';

  /// The row of it in the settings, under its name and at its end.
  UpdateRowWords get row => const UpdateRowWords();
  UpdateLookingWords get looking => const UpdateLookingWords();
  UpdateCurrentWords get current => const UpdateCurrentWords();
  UpdateNeverLookedWords get neverLooked => const UpdateNeverLookedWords();
  UpdateNoAnswerWords get noAnswer => const UpdateNoAnswerWords();
  String get look => 'Procurar';
  String get lookAgain => 'Procurar de novo';
  String get tryAgain => 'Tentar de novo';
  String get tooSoon => 'Procurei há menos de um minuto. Espere um pouco.';
  UpdateOfferWords get offer => const UpdateOfferWords();
  UpdateGoingWords get going => const UpdateGoingWords();
  UpdateStepsWords get steps => const UpdateStepsWords();
  UpdateLeavingWords get leaving => const UpdateLeavingWords();
  UpdateLeftWords get left => const UpdateLeftWords();

  /// Who began an update, or left it.
  UpdateWhomWords get whom => const UpdateWhomWords();
  String get tooLate => 'Não deu tempo de cancelar. A troca já tinha começado.';
  String get notLeft => 'Não deu para cancelar. O computador do FoldBots não respondeu.';
  UpdateLateWords get late => const UpdateLateWords();
  String get status => 'scripts/first-bot.sh status';
  String get bring => 'scripts/first-bot.sh update';
  String get commandCopied => 'Comando copiado';
  UpdateDoneWords get done => const UpdateDoneWords();
  String arrived(String date) => 'Pronto. O FoldBots está na versão de $date.';
  UpdateFailedWords get failed => const UpdateFailedWords();
  UpdateHistoryWords get history => const UpdateHistoryWords();
  UpdateThreeTimesWords get threeTimes => const UpdateThreeTimesWords();
  UpdateWentBackWords get wentBack => const UpdateWentBackWords();

  /// It ended in a way that this app does not know.
  UpdateEndedWords get ended => const UpdateEndedWords();
  UpdateComputerWords get computer => const UpdateComputerWords();

  /// Over whatever is open, while the version changes and after.
  UpdateBandWords get band => const UpdateBandWords();
  String get cannotSend => 'Ainda não dá para enviar. O texto continua aqui.';
  String get cannotAnswer => 'Ainda não dá para responder. O FoldBots volta em alguns minutos.';

  /// The strip over the list.
  UpdateNoticeWords get notice => const UpdateNoticeWords();
}

class UpdateRowWords {
  const UpdateRowWords();
  String get preparing => 'Preparando a versão nova';
  String get leaving => 'Cancelando';
  String get changing => 'Trocando de versão';
  String get underWay => 'Atualizando';
  String get fresh => 'Nova';
}

class UpdateLookingWords {
  const UpdateLookingWords();
  String get head => 'Procurando';
  String get says => 'Procurando uma versão nova…';
}

class UpdateCurrentWords {
  const UpdateCurrentWords();
  String get head => 'Em dia';
  String get says => 'Você já tem a versão mais nova.';
  String hint(String date) => 'Ela é de $date. O FoldBots só procura outra quando você abre esta página.';
}

class UpdateNeverLookedWords {
  const UpdateNeverLookedWords();
  String get head => 'Versão em uso';
  String get says => 'Falta procurar uma versão nova.';
  String get hint => 'O FoldBots procura quando você abre esta página.';
}

class UpdateNoAnswerWords {
  const UpdateNoAnswerWords();
  String get head => 'Sem resposta';
  String get says => 'Não deu para procurar.';
  String get hint =>
      'O computador não conseguiu falar com o lugar de onde vêm as versões. Veja se ele está com internet. Nada mudou.';

  /// It is the owner's computer that did not answer.
  String get computer => 'O computador do FoldBots não respondeu. Veja se ele está ligado. Nada mudou.';
}

class UpdateOfferWords {
  const UpdateOfferWords();
  String get head => 'Versão nova';
  String says(String date) => 'Há uma versão nova, de $date.';
  String get changes => 'O que muda';
  String more(int n) => 'E mais ${_count(n, 'mudança', 'mudanças')}.';
  String get internal => 'Só correções internas.';

  /// The last look got no answer, and this is what the one before found.
  String get old => 'Não deu para procurar outra mais nova agora.';
  String working(int n) => '$n ${_plural(n, 'bot está', 'bots estão')} trabalhando agora.';
  String waiting(int n) => '$n ${_plural(n, 'bot espera', 'bots esperam')} sua resposta agora.';
  String both(int working, int waiting) =>
      '$working ${_plural(working, 'bot está', 'bots estão')} trabalhando agora, e $waiting ${_plural(waiting, 'espera', 'esperam')} sua resposta.';
  String get nobody => 'Nenhum bot está trabalhando agora.';

  // The engine may take up a turn that the change cut, by how it is set. It never does an approval that was open, nor a
  // turn that had not begun. So that a bot goes on is no more than possible.
  String get stops =>
      'O bot que estiver trabalhando na hora da troca para no meio. Talvez ele continue quando o FoldBots voltar. Se não continuar, peça de novo.';
  String get stopsWaiting =>
      'O bot que estiver trabalhando ou esperando sua resposta na hora da troca para no meio. Talvez ele continue quando o FoldBots voltar. Se não continuar, peça de novo.';
  String get then =>
      'Preparar leva alguns minutos, e tudo continua funcionando. No fim, o FoldBots para por mais alguns minutos e volta sozinho. Depois, só dá para voltar à versão de antes pelo computador.';
  String get start => 'Atualizar';
  String get confirm => 'Confirmar: atualizar';
  String get cancel => 'Cancelar';
  String get silent => 'A atualização não começou. O computador do FoldBots não respondeu.';
  String get refused => 'A atualização não começou. Tente de novo.';
  String get newer => 'Chegou uma versão ainda mais nova. Veja o que muda.';
  String get gone => 'Esta versão não está mais disponível.';
}

class UpdateGoingWords {
  const UpdateGoingWords();
  String get head => 'Atualizando';
  String step(int n) => 'Passo $n de 3';
  String get fetching => 'Baixando a versão nova.';
  String get building => 'Montando a versão nova.';
  String get stillWorks => 'Tudo continua funcionando, e você pode sair daqui.';

  /// `when`: "às 14:20". `whom`: one of [UpdateWhomWords], or nothing of this device.
  String began(String when, String whom) => 'Começou $when$whom.';
  String get leave => 'Cancelar a atualização';
  String get changing => 'Trocando de versão.';
  String get comesBack => 'O FoldBots volta sozinho em alguns minutos. Você não precisa fazer nada.';

  /// A part of it that this app does not know.
  String get other => 'O FoldBots está sendo atualizado.';
}

class UpdateStepsWords {
  const UpdateStepsWords();
  UpdateFetchWords get fetch => const UpdateFetchWords();
  UpdateBuildWords get build => const UpdateBuildWords();
  UpdateChangeWords get change => const UpdateChangeWords();

  /// Read aloud after each step.
  String get done => ', feito';
  String get now => ', agora';
  String get later => ', falta';
}

class UpdateFetchWords {
  const UpdateFetchWords();
  String get says => 'Baixar a versão nova';
  String? get hint => null;
}

class UpdateBuildWords {
  const UpdateBuildWords();
  String get says => 'Montar a versão nova';
  String get hint => 'É a parte mais demorada.';
}

class UpdateChangeWords {
  const UpdateChangeWords();
  String get says => 'Trocar de versão';
  String get hint => 'O FoldBots para por alguns minutos e volta sozinho. O bot que estiver trabalhando para no meio.';
}

class UpdateLeavingWords {
  const UpdateLeavingWords();
  String get head => 'Cancelando';
  String get says => 'Cancelando a atualização…';
  String get hint => 'Tudo continua funcionando.';
}

class UpdateLeftWords {
  const UpdateLeftWords();
  String get head => 'Cancelada';
  String get says => 'A atualização foi cancelada.';
  String hint(String date) => 'Nada mudou. Você continua na versão de $date.';
  String get see => 'Ver a versão nova';
  String at(String when, String whom) => 'Cancelada $when$whom.';
}

class UpdateWhomWords {
  const UpdateWhomWords();
  String get computer => ', no computador';
  String device(String name) => ', por $name';
}

class UpdateLateWords {
  const UpdateLateWords();
  String get says => 'Está demorando mais que o normal.';
  String get hint => 'No computador, abra a pasta do FoldBots e rode este comando. Ele diz o que está acontecendo.';
  String get then => 'Se o FoldBots voltar antes, esta página muda sozinha.';
}

class UpdateDoneWords {
  const UpdateDoneWords();
  String get head => 'Atualizado';
  String says(String date) => 'O FoldBots está na versão de $date.';
  String get hint =>
      'As conversas continuam onde estavam. Se um bot parou no meio e não continuar sozinho, peça de novo.';
}

class UpdateFailedWords {
  const UpdateFailedWords();
  String get head => 'Não atualizou';
  String get says => 'A atualização não deu certo, e nada mudou.';
  String stays(String date) => 'Você continua na versão de $date.';

  /// Null: [UpdateHistoryWords] or [UpdateComputerWords] says it.
  ({String says, String then})? why(UpdateProblemKnown of) => switch (of) {
    .historyChanged || .needsComputer => null,
    .noRoom => (says: 'Faltou espaço no computador.', then: 'Apague nele o que você não usa mais e tente de novo.'),
    .networkLost => (says: 'A internet do computador caiu no meio.', then: 'Quando ela voltar, tente de novo.'),
    .cannotBuild => (
      says: 'A versão nova não pôde ser montada.',
      then: 'Confira a internet do computador e tente de novo. Se falhar outra vez, espere a próxima versão.',
    ),
    .interrupted => (says: 'O computador desligou no meio.', then: 'Agora que ele voltou, tente de novo.'),
  };
  UpdateFailedUnknownWords get unknown => const UpdateFailedUnknownWords();
}

class UpdateFailedUnknownWords {
  const UpdateFailedUnknownWords();
  String get says => 'O computador não disse o motivo.';
  String get then => 'Tente de novo.';
}

class UpdateHistoryWords {
  const UpdateHistoryWords();
  String get says => 'O histórico das versões mudou.';
  String get hint =>
      'A versão nova não é continuação da que você usa, então nada foi instalado. Se não foi você que mudou, pode ter sido outra pessoa.';
  String get first => 'Veja no computador antes de continuar.';
  String get run => 'Na pasta do FoldBots, rode:';
}

class UpdateThreeTimesWords {
  const UpdateThreeTimesWords();
  String get says => 'Esta versão já falhou 3 vezes.';
  String hint(String date) =>
      'Nada mudou, e você continua na versão de $date. Para tentar outra vez, abra a pasta do FoldBots no computador e rode este comando.';
  String get then => 'Quando sair outra versão, o botão volta a aparecer aqui.';
}

class UpdateWentBackWords {
  const UpdateWentBackWords();
  String says(String date) => 'A versão nova não ligou, e o FoldBots voltou para a de $date.';
  String get hint => 'Nenhuma conversa se perdeu. Se um bot parou no meio e não continuar sozinho, peça de novo.';
}

class UpdateEndedWords {
  const UpdateEndedWords();
  String get head => 'Terminou';
  String get says => 'A última atualização terminou.';
  String hint(String date) => 'O FoldBots está na versão de $date.';
}

class UpdateComputerWords {
  const UpdateComputerWords();
  String get head => 'No computador';
  String get says => 'Esta atualização precisa ser feita no computador.';
  String hint(String? date) =>
      '${date == null ? '' : 'É a versão de $date. '}No computador, abra a pasta do FoldBots e rode este comando.';
}

class UpdateBandWords {
  const UpdateBandWords();
  String get label => 'Situação do FoldBots';
  UpdateBandChangingWords get changing => const UpdateBandChangingWords();
  UpdateBandLateWords get late => const UpdateBandLateWords();
  UpdateBandBackWords get back => const UpdateBandBackWords();
  String get copy => 'Copiar o texto';
  String get copied => 'Texto copiado.';
  String get reload => 'Recarregar';
  String get confirm => 'Confirmar: recarregar';
}

class UpdateBandChangingWords {
  const UpdateBandChangingWords();
  String get says => 'Trocando de versão';
  String get hint => 'O FoldBots volta sozinho em alguns minutos.';
}

class UpdateBandLateWords {
  const UpdateBandLateWords();
  String get says => 'Está demorando mais que o normal';
  String get hint => 'No computador, abra a pasta do FoldBots e rode:';
}

class UpdateBandBackWords {
  const UpdateBandBackWords();
  String get says => 'O FoldBots foi atualizado';
  String get hint => 'Envie ou copie o que você escreveu, e recarregue a página.';
  String get loses => 'O texto que você escreveu vai se perder.';
}

class UpdateNoticeWords {
  const UpdateNoticeWords();
  String get label => 'Atualização';
  String began(String device) => '$device começou uma atualização';
  String get mine => 'Entendi';
  UpdateNoticeFailedWords get failed => const UpdateNoticeFailedWords();
  UpdateNoticeWentBackWords get wentBack => const UpdateNoticeWentBackWords();
  String get why => 'Ver o motivo';
}

class UpdateNoticeFailedWords {
  const UpdateNoticeFailedWords();
  String get says => 'A atualização não deu certo';
  String get hint => 'Nada mudou.';
}

class UpdateNoticeWentBackWords {
  const UpdateNoticeWentBackWords();
  String get says => 'A versão nova não ligou';
  String hint(String date) => 'O FoldBots voltou para a de $date.';
}

class CopyWords {
  const CopyWords();
  String get copy => 'Copiar';
  String get copied => 'Copiado';
  String get failed => 'Não deu para copiar. Selecione o texto e copie.';
}

class DeviceWords {
  const DeviceWords();
  String named(String browser, String system) => '$browser no $system';
  String get browser => 'Navegador';
}

class TimeWords {
  const TimeWords();
  String get now => 'agora';
  String minutesAgo(int n) => 'há $n min';
  String since(String time) => 'desde $time';
  String get yesterday => 'ontem';

  /// The same day, alone on its line.
  String get yesterdayLabel => 'Ontem';
  String get today => 'Hoje';
  String get todayWord => 'hoje';
  String onDay(String day) => 'em\u00a0$day';
  String onDate(String date) => 'Em $date';
  String atClock(String time) => 'Às $time';
  String dayAt(String day, String time) => '$day às $time';
  String hour(String hour) => '${int.parse(hour)}h';
  String byClock(String time) => 'às $time';
  String dayOfMonth(int day, String month, int? year) => '$day de $month${year == null ? '' : ' de $year'}';
}

class NamesWords {
  const NamesWords();
  String two(String first, String second) => '$first e $second';
  String more(String first, int others) => '$first e mais $others';
}

class PlacesWords {
  const PlacesWords();
  String get label => 'Lugares';
  String get bots => 'Bots';
  String get tasks => 'Tarefas';
  String get routines => 'Rotinas';
  String get library => 'Biblioteca';
  String get settings => 'Ajustes';
  String get favorites => 'Favoritos';
  String get actions => 'Ações';
  String get newRequest => 'Novo pedido';
  String waiting(int n) => '$n ${_plural(n, 'precisa', 'precisam')} de você';
  String notYet(String place) => '$place: ainda não existe nesta versão.';
}

class CreateWords {
  const CreateWords();
  String get label => 'Criar';
  String get open => 'Novo pedido, bot ou canal';
  String get close => 'Fechar';
  CreateRequestWords get request => const CreateRequestWords();
  CreateBotWords get bot => const CreateBotWords();
  CreateChannelWords get channel => const CreateChannelWords();
}

class CreateRequestWords {
  const CreateRequestWords();
  String get name => 'Novo pedido';
  String get says => 'Para um bot ou um canal';
}

class CreateBotWords {
  const CreateBotWords();
  String get name => 'Novo bot';
  String get says => 'Um nome e uma função bastam';
}

class CreateChannelWords {
  const CreateChannelWords();
  String get name => 'Novo canal';
  String get says => 'Uma conversa com vários bots';
}

class NewBotWords {
  const NewBotWords();
  String get title => 'Novo bot';
  String get firstTitle => 'Seu primeiro bot';
  String get back => 'Voltar';
  String get making => 'Criando';
  String get kept => 'O que você preencheu ficou guardado.';
  String get resumed => 'Continuando de onde você parou.';
  String get dropped => 'Pronto, do começo.';
  String get othersAreTold => 'Seus outros aparelhos vão mostrar um aviso sobre esta pasta.';
  String get ideas => 'Ideias';

  /// The home of who never had a bot.
  NewBotFirstWords get first => const NewBotFirstWords();

  /// The home with no bot yet, while one is being made.
  NewBotOnItsWayWords get onItsWay => const NewBotOnItsWayWords();

  /// The home of an owner who had a bot, and has none now.
  NewBotEmptySpaceWords get emptySpace => const NewBotEmptySpaceWords();

  /// Each question of the first bot, and what stands under it.
  NewBotLookWords get look => const NewBotLookWords();
  NewBotNameWords get name => const NewBotNameWords();
  NewBotJobWords get job => const NewBotJobWords();
  NewBotFolderWords get folder => const NewBotFolderWords();
  NewBotRestWords get rest => const NewBotRestWords();
  String get goOn => 'Continuar';
  String get make => 'Criar bot';
  String get again => 'Tentar de novo';
  String get answered => 'O que você já respondeu';
  String get change => 'Mudar';
  String then(String things) => 'Depois: $things.';
  String get thenOnlyCheck => 'Depois é só conferir e criar.';

  /// Inside a sentence, as what is still to come or missing.
  NewBotThingsWords get things => const NewBotThingsWords();
  NewBotPartsWords get parts => const NewBotPartsWords();
  String missing(String things, int n) => '${_plural(n, 'Falta', 'Faltam')} $things.';
  String list(List<String> things) =>
      things.length < 2 ? things.join() : '${things.sublist(0, things.length - 1).join(', ')} e ${things.last}';
  String counted(int n, int max) => '$n de $max';
  NewBotWrongWords get wrong => const NewBotWrongWords();

  /// The service made no bot. `why`: what stopped it.
  NewBotFailedWords get failed => const NewBotFailedWords();
  NewBotLimitWords get limit => const NewBotLimitWords();

  /// Its conversation, with nothing in it yet.
  NewBotArrivedWords get arrived => const NewBotArrivedWords();
}

class NewBotFirstWords {
  const NewBotFirstWords();
  String get head => 'Primeiro bot';
  String get says => 'Este vai ser o seu primeiro bot.';
  String get what =>
      'Um bot trabalha no seu computador enquanto você faz outra coisa. Você pede por aqui, e a resposta chega aqui.';
  String get start => 'Escolher o rosto';
  String get noneYet => 'Nenhum bot ainda.';
  String waits(String? name) => '${name ?? 'Seu primeiro bot'} está esperando você.';
  String missing(String things, int n) =>
      '${_plural(n, 'Falta', 'Faltam')} $things. O que você respondeu está guardado.';
  String get onlyToCheck => 'Só falta conferir e criar.';
  String get goOn => 'Continuar';
  String get again => 'Começar de novo';
}

class NewBotOnItsWayWords {
  const NewBotOnItsWayWords();
  String get head => 'Criando o bot';
  String says(String? name) => '${name ?? 'O bot'} está sendo criado.';
  String get what => 'Isso pode levar um momento. Quando terminar, o bot aparece aqui.';
  String get follow => 'Acompanhar';
}

class NewBotEmptySpaceWords {
  const NewBotEmptySpaceWords();
  String get head => 'Novo bot';
  String get says => 'Este espaço está vazio.';
  String get what => 'Um nome e uma função bastam.';
  String get start => 'Criar um bot';
}

class NewBotLookWords {
  const NewBotLookWords();
  String get asks => 'Que rosto o bot vai ter?';
  String get hint => 'É por ele que você acha o bot nas listas. Mude o que quiser, ou siga assim.';
  String asksAgain(String? name) => 'Este é o rosto ${name == null ? 'do bot' : 'de $name'}.';
  String get hintAgain => 'Mude o que quiser, ou siga assim.';
  String get draw => 'Sortear';
  String get more => 'Olhos e temperamento';
  String get change => 'Mudar o rosto';
}

class NewBotNameWords {
  const NewBotNameWords();
  String get asks => 'Que nome o bot vai ter?';
  String get hint => 'É assim que você vai chamar por ele nas conversas.';
  List<String> get ideas => const ['Nuno', 'Mel', 'Zeca', 'Lina'];
  String get other => 'Outro nome';
  String get example => 'Ex.: Lina';
  String get label => 'Nome';
}

class NewBotJobWords {
  const NewBotJobWords();
  String asks(String? name) => 'O que ${name ?? 'este bot'} vai fazer?';
  String get hint => 'Escolha uma ideia, ou escreva a sua em uma ou duas palavras.';
  String get other => 'Outra coisa';
  String get example => 'Ex.: Integrações';
  String get label => 'Função';

  /// `does` goes to the service as what the bot is for, in the words the owner saw. `requests` are the
  /// first ones to make.
  List<({String name, String does, List<String> requests})> get ideas => const [
    (
      name: 'Textos',
      does: 'Escreve, revisa e resume.',
      requests: ['Escreva um convite para um almoço', 'Faça um modelo de carta', 'Resuma um texto que eu vou colar'],
    ),
    (
      name: 'Contas',
      does: 'Soma gastos, monta planilhas e organiza recibos.',
      requests: [
        'Monte uma planilha de gastos do mês',
        'Faça um modelo de recibo',
        'Some os valores que eu vou mandar',
      ],
    ),
    (
      name: 'Site',
      does: 'Cria páginas e cuida delas.',
      requests: ['Crie uma página com o meu contato', 'Faça uma página de convite', 'Diga o que um site precisa ter'],
    ),
    (
      name: 'Agenda',
      does: 'Organiza datas, prazos e listas.',
      requests: ['Monte uma lista para a semana', 'Planeje uma festa para 20 pessoas', 'Faça uma lista de compras'],
    ),
    (
      name: 'Fotos',
      does: 'Separa, renomeia e organiza imagens.',
      requests: ['Crie uma pasta para cada mês', 'Diga como organizar minhas fotos', 'Sugira nomes para os arquivos'],
    ),
    (
      name: 'Pesquisa',
      does: 'Procura, compara e resume.',
      requests: [
        'Compare três jeitos de guardar fotos',
        'Resuma uma página que eu vou mandar',
        'Monte um roteiro de três dias',
      ],
    ),
  ];
}

class NewBotFolderWords {
  const NewBotFolderWords();
  String asks(String? name) => 'Onde ${name ?? 'o bot'} vai trabalhar?';
  String get hint => 'Cada bot tem uma pasta no seu computador. O trabalho fica guardado nela.';
  String get fresh => 'Em uma pasta nova';
  String get existing => 'Em uma que já existe';
  String get existingHint => 'Melhor se os arquivos já estão no computador.';
  String get choose => 'Escolher a pasta';
  String get label => 'Pasta';
  String chosen(String path) => 'Pasta: $path';
  String get notNamed => 'Uma pasta nova';
  String get useFresh => 'Usar uma pasta nova';
  String get touches => 'O bot vai mexer direto nos arquivos desta pasta.';
  String get noWayBack => 'O que ele mudar ou apagar não volta sozinho. Guarde uma cópia.';
  String get git => 'Esta pasta é um projeto com git. Antes de usar o git nela, veja o que o bot mudou.';
}

class NewBotRestWords {
  const NewBotRestWords();
  String asks(String? name) => '${name ?? 'O bot'} já pode começar.';
  String get hint => 'Isto já vem escolhido. Mude agora, ou depois, no lápis da conversa.';
  String make(String? name) => 'Criar ${name ?? 'o bot'}';
}

class NewBotThingsWords {
  const NewBotThingsWords();
  String get look => 'o rosto';
  String get name => 'o nome';
  String get job => 'a função';
  String get folder => 'a pasta';
}

class NewBotPartsWords {
  const NewBotPartsWords();
  String get look => 'Rosto';
  String get name => 'Nome';
  String get job => 'Função';
  String get folder => 'Pasta';
}

class NewBotWrongWords {
  const NewBotWrongWords();
  NewBotWrongNameWords get name => const NewBotWrongNameWords();
  NewBotWrongJobWords get job => const NewBotWrongJobWords();
  String get folder => 'Escolha a pasta do bot.';
  NewBotWrongTakenWords get taken => const NewBotWrongTakenWords();
}

class NewBotWrongNameWords {
  const NewBotWrongNameWords();
  String get first => 'Escolha uma ideia ou escreva um nome.';
  String get quick => 'Escreva um nome.';
}

class NewBotWrongJobWords {
  const NewBotWrongJobWords();
  String get first => 'Escolha uma ideia ou escreva a sua.';
  String get quick => 'Escreva a função em uma ou duas palavras.';
}

class NewBotWrongTakenWords {
  const NewBotWrongTakenWords();
  String bot(String name) => 'Já existe um bot chamado $name. Escolha outro nome.';
  String channel(String name) => 'Já existe um canal chamado $name. Escolha outro nome.';
  String space(String name) => 'Já existe um espaço chamado $name. Escolha outro nome.';
}

class NewBotFailedWords {
  const NewBotFailedWords();
  NewBotFailedNoContactWords get noContact => const NewBotFailedNoContactWords();
  String get noRoom => 'Não há lugar para mais um bot.';
  String get notOffered => 'Este serviço não cria mais um bot assim.';
  String get noSpace => 'O espaço deste bot não existe mais.';

  /// Where no other folder can be chosen: the new one has the name of what the bot does.
  String get onlyFolder => 'Um bot não pode começar nesta pasta agora. Com outra função, a pasta é outra.';
  NewBotFailedKeptWords get kept => const NewBotFailedKeptWords();
  String get keptToo => 'O bot não foi criado, e o que você preencheu continua aqui.';
  NewBotFailedIsItOnWords get isItOn => const NewBotFailedIsItOnWords();

  /// It and the next only where a bot can be removed.
  String get full => 'Feche programas no computador ou remova um bot que você não usa. Depois, tente de novo.';
  String get noRoomDo => 'Remova um que você não usa mais para dar lugar a outro.';
}

class NewBotFailedNoContactWords {
  const NewBotFailedNoContactWords();
  String get first => 'O computador não respondeu.';
  String get quick => 'O computador do FoldBots não respondeu.';
}

class NewBotFailedKeptWords {
  const NewBotFailedKeptWords();
  String get first => 'O bot não foi criado, e suas respostas continuam aqui.';
  String get quick => 'O bot não foi criado. O que você preencheu continua aqui.';
}

class NewBotFailedIsItOnWords {
  const NewBotFailedIsItOnWords();
  String get first => 'Veja se o computador está ligado.';
  String get quick => 'Veja se o computador está ligado e tente de novo.';
}

class NewBotLimitWords {
  const NewBotLimitWords();
  String get head => 'Sem lugar';
  NewBotLimitBotsWords get bots => const NewBotLimitBotsWords();
  NewBotLimitConversationsWords get conversations => const NewBotLimitConversationsWords();
}

class NewBotLimitBotsWords {
  const NewBotLimitBotsWords();
  String get says => 'Já são 50 bots, o máximo.';
  String get what => 'Contam os de todos os espaços.';
  String get remove => 'Remova um que você não usa mais para dar lugar a outro. A conversa fica, só para leitura.';
  String get go => 'Ver os bots';
}

class NewBotLimitConversationsWords {
  const NewBotLimitConversationsWords();
  String get says => 'Bots e canais já somam 100, o máximo.';
  String get what => 'Contam os de todos os espaços.';
  String get remove => 'Remova um bot ou apague um canal que você não usa mais.';
  String get go => 'Ver o início';
}

class NewBotArrivedWords {
  const NewBotArrivedWords();
  String says(String name) => '$name chegou.';
  String get hint => 'Peça uma coisa pequena, para ver como funciona.';
  String get ideas => 'Ideias de primeiro pedido';
  List<String> get requests => const [
    'Diga como você pode me ajudar',
    'Faça uma lista do que você precisa',
    'Sugira por onde começar',
  ];
  String get whatIsThere => 'Conte o que há nesta pasta';

  /// Its folder and a full stop come after it, and then `askFirst`.
  String worksIn(String name) => '$name trabalha em';
  String get askFirst => 'Peça a primeira coisa.';
  String get canLeave => 'Pode sair daqui. O trabalho continua no computador, e a resposta chega nesta conversa.';
}

class FaceWords {
  const FaceWords();
  String get title => 'Rosto';
  String get done => 'Pronto';
  String get parts => 'Partes do rosto';

  /// The parts, as their tabs say them.
  List<String> get tabs => const ['Forma', 'Cor', 'Olhos', 'Boca', 'Detalhe', 'Jeito'];
  String tempers(TemperamentKnown of) => switch (of) {
    .calm => 'Mexe pouco',
    .shy => 'Desvia o olhar',
    .lively => 'Pula mais',
    .curious => 'Olha o que você escreve',
  };

  /// "Menta, curioso".
  String both(String paint, String temper) => '$paint, ${temper.toLowerCase()}';
}

class WorkWords {
  const WorkWords();
  String get title => 'Como trabalha';

  /// "Opus 5.6, age direto, pergunta só para enviar".
  String all(String strength, String acts, String publishes) =>
      '$strength, ${acts.toLowerCase()}, ${publishes.toLowerCase()}';
  WorkStrengthWords get strength => const WorkStrengthWords();
  WorkActsWords get acts => const WorkActsWords();
  WorkPublishesWords get publishes => const WorkPublishesWords();
}

class WorkStrengthWords {
  const WorkStrengthWords();
  String get name => 'Modelo';
  ({String name, String says}) choices(StrengthKnown of) => switch (of) {
    .strongest => (name: 'Opus 5.6', says: 'Acerta mais em tarefas longas ou difíceis, e demora mais.'),
    .fastest => (name: 'Sonnet 5.6', says: 'Responde antes e gasta menos do seu plano.'),
  };
  String get note => 'Usa o Claude Code que já está neste computador, com a sua conta. Não há nada para digitar.';
  ({String name, String says}) phrases(StrengthKnown of) => switch (of) {
    .strongest => (name: 'Usa o Opus 5.6', says: 'Acerta mais em tarefas difíceis, e demora mais.'),
    .fastest => (name: 'Usa o Sonnet 5.6', says: 'Responde antes, e gasta menos do seu plano.'),
  };
}

class WorkActsWords {
  const WorkActsWords();
  String get name => 'Como age';
  ({String name, String says}) choices(ActsKnown of) => switch (of) {
    .directly => (name: 'Age direto', says: 'Muda arquivos e roda comandos na pasta, sem parar para perguntar.'),
    .asksFirst => (name: 'Pergunta antes', says: 'Cada arquivo que muda e cada comando esperam o seu sim.'),
  };
  String get locked => 'Ainda não dá para escolher: o app ainda não mostra os pedidos deste bot.';
  ({String name, String says}) phrases(ActsKnown of) => switch (of) {
    .directly => (name: 'Age direto na pasta', says: 'Muda arquivos e roda comandos sem parar para perguntar.'),
    .asksFirst => (name: 'Pergunta antes de agir', says: 'Cada mudança na pasta espera o seu sim.'),
  };
}

class WorkPublishesWords {
  const WorkPublishesWords();
  String get name => 'Para publicar';
  ({String name, String says}) choices(PublishesKnown of) => switch (of) {
    .asksAlways => (
      name: 'Pergunta sempre',
      says: 'Antes de guardar uma versão no seu projeto e antes de enviar para fora.',
    ),
    .asksToSend => (
      name: 'Pergunta só para enviar',
      says:
          'Guarda versões no seu projeto. Antes de enviar ao repositório que você divide com outras pessoas, pergunta.',
    ),
    .onItsOwn => (
      name: 'Envia o que é dele',
      says: 'Envia sozinho para uma parte separada do repositório, só com o trabalho dele (um “branch”). A versão principal não muda.',
    ),
  };
  String get locked => 'Não dá para escolher: este bot usa o seu acesso ao Claude e poderia publicá-lo sem você ver.';
  ({String name, String says}) phrases(PublishesKnown of) => switch (of) {
    .asksAlways => (name: 'Pergunta antes de publicar', says: 'Até para guardar uma versão no seu projeto.'),
    .asksToSend => (name: 'Pergunta antes de enviar', says: 'Só manda o trabalho para fora com o seu sim.'),
    .onItsOwn => (
      name: 'Envia o que é dele',
      says: 'Só para uma parte separada do repositório. A versão principal não muda.',
    ),
  };
}

class FoldersWords {
  const FoldersWords();
  String get title => 'Escolher a pasta';
  String get where => 'No computador do FoldBots';
  String get write => 'Escreva o caminho ou escolha abaixo';
  String get example => 'Projetos/cartazes';
  String get home => 'Sua pasta pessoal';
  String get above => 'Subir';
  String up(String? to) => 'Subir para ${to ?? 'sua pasta pessoal'}';

  /// While the list is on its way.
  String get reading => 'As pastas ficam no computador do FoldBots.';
  String get openOnly => 'Só para abrir';
  String get holdsBot => 'Um bot trabalha aqui dentro';
  String worksHere(String bot) => '$bot trabalha aqui';
  String get aBotWorksHere => 'Um bot trabalha aqui';
  String worksHereAlready(String bot) => '$bot já trabalha nesta pasta.';
  String get aBotWorksHereAlready => 'Um bot já trabalha nesta pasta.';
  String get inHoldsBot => 'Um bot já trabalha aqui dentro. Escolha outra pasta.';
  String get inOpenOnly => 'Um bot não pode trabalhar nesta pasta. Escolha uma dentro dela.';
  String get make => 'Criar uma pasta aqui';
  String get makeName => 'Nome da pasta nova';
  String get makeIt => 'Criar';
  String makeWritten(String name) => 'Criar “$name”';
  FoldersNamedWords get named => const FoldersNamedWords();
  String get isNew => 'Esta pasta ainda não existe. Ela será criada junto com o bot.';
  String get noneInside => 'Não há outras pastas aqui dentro.';
  String get notShown => 'Não aparecem: pastas ocultas, de programas e as que outras pessoas podem mudar.';
  String use(String name) => 'Usar “$name”';

  /// At the foot, while the open folder cannot be used.
  FoldersThenWords get then => const FoldersThenWords();
  FoldersNoContactWords get noContact => const FoldersNoContactWords();
  String wrong(FolderProblemKnown of) => switch (of) {
    .missing => 'Esta pasta não existe no computador.',
    .exists => 'Já existe uma pasta com esse nome.',
    .topFolder => 'Escolha uma pasta dentro desta.',
    .takenByBot => 'Um bot já trabalha nesta pasta. Escolha outra.',
    .notAllowed => 'Um bot não pode trabalhar nesta pasta. Escolha outra.',
    .othersCanWrite => 'Outras pessoas deste computador podem mudar esta pasta. Escolha outra.',
    .cannotWork => 'Um bot não pode começar nesta pasta agora. Escolha outra.',
  };
  String takenBy(String bot) => '$bot já trabalha nesta pasta. Escolha outra.';
}

class FoldersNamedWords {
  const FoldersNamedWords();
  String get empty => 'Escreva o nome da pasta.';
  String get hidden => 'O nome não pode começar com ponto.';
  String get exists => 'Já existe uma pasta com esse nome.';
  String get impossible => 'Uma pasta não pode ter esse nome.';
}

class FoldersThenWords {
  const FoldersThenWords();
  String get start => 'Abra uma pasta para começar.';
  String get open => 'Abra a pasta em que o bot vai trabalhar.';
  String get another => 'Abra outra pasta.';
  String get makeOrOpen => 'Crie esta pasta ou abra outra.';
  String get above => 'Abra uma das pastas acima.';
}

class FoldersNoContactWords {
  const FoldersNoContactWords();
  String get head => 'Sem contato';
  String get says => 'O computador não respondeu.';
  String get what =>
      'As pastas ficam nele. Veja se está ligado e tente de novo. O que você já preencheu continua guardado.';
  String get again => 'Tentar de novo';
}

class FolderNoticeWords {
  const FolderNoticeWords();
  String get label => 'Bot em uma pasta sua';
  String works(String bot, String folder) => '$bot trabalha na sua pasta $folder';
  String worked(String bot, String folder) => '$bot trabalhou na sua pasta $folder';
  String several(int n) => '$n bots trabalham em pastas suas';
  String get gone => 'Já foi removido.';

  /// This device put the same bot in a folder before, and cannot dismiss what waits behind that.
  String get onAnother => 'Só outro aparelho seu pode dispensar este aviso.';

  /// Those of the same bots that wait behind the ones shown.
  String waiting(int n) => 'Mais $n ${_plural(n, 'pasta', 'pastas')}';

  /// `by`: "Às 14:20, por Telefone azul".
  String waits(String bot, String folder, String by) => '$bot na pasta $folder. $by.';
  String get reading => 'Lendo os avisos';
  FolderNoticePageWords get page => const FolderNoticePageWords();
}

class FolderNoticePageWords {
  const FolderNoticePageWords();
  String get back => 'Voltar';
  String get head => 'Não foi você';
  String works(String bot, String folder) => '$bot trabalha direto na sua pasta $folder.';
  String worked(String bot, String folder) => '$bot trabalhou direto na sua pasta $folder.';
  String several(int n) => '$n bots trabalham direto em pastas suas.';

  /// `when`: "hoje às 14:20".
  String by(String device, String when) =>
      'Isso foi feito no aparelho $device, $when. Se ele não está com você, faça isto agora:';
  String get removeDevice => 'Remover o aparelho';
  String stopsAtOnce(String device) => '$device para de entrar na hora.';
  String deviceLeft(String device) => '$device já saiu';
  String get cannotEnter => 'Ele não entra mais no FoldBots.';
  String botLeft(String bot) => '$bot já saiu';
  String get stayed => 'A pasta e a conversa ficaram.';
  String get read => 'Ler o que foi pedido';
  String readOf(String bot) => 'Ler a conversa de $bot';
  String inTalk(String bot) => 'Na conversa de $bot.';
  String get look =>
      'Olhe o que mudou na pasta antes de abrir ou rodar algo dela. O FoldBots não traz arquivos de volta: só uma cópia sua traz.';
  String get stolen => 'Se o aparelho foi roubado, saia da sua conta do Claude em todos os lugares e entre de novo.';
  String get solved => 'Já resolvi, tirar o aviso';
  String get dismissed => 'Aviso dispensado em todos os aparelhos.';
  String get refused => 'O serviço não dispensou o aviso. Ele continua aqui.';
  String get noContact => 'Sem conexão com o FoldBots. O aviso continua aqui.';
}

class HomeWords {
  const HomeWords();
  String get waiting => 'Precisam de você';

  /// The line of a bot nobody has written to.
  String get ready => 'Pronto para o primeiro pedido.';
  String get noneWaiting => 'Ninguém precisa de você agora.';
  String get working => 'Trabalhando';
  String get talks => 'Conversas';
  String get question => 'Pergunta';
  String get stopped => 'Parou';
  String get finished => 'Terminou';
  String finishedCount(int n) => _count(n, 'terminou', 'terminaram');
  String requestCount(int n) => _count(n, 'pedido', 'pedidos');
  String newCount(int n) => _count(n, 'nova', 'novas');
  String unreadLabel(int n) => _count(n, 'mensagem não lida', 'mensagens não lidas');
  String you(String text) => 'Você: $text';

  /// What a bot asks, in the channel where it asks.
  String inChannel(String channel, String text) => '$channel: $text';
  String get openSearch => 'Buscar';
  String get closeSearch => 'Fechar a busca';
  String get search => 'Buscar bot ou canal';
  String noMatch(String query) => 'Nenhum bot ou canal com “$query”.';
}

class ThemeWords {
  const ThemeWords();
  String get label => 'Tema';

  /// What the row in the settings says while the theme is the device's.
  String get asDevice => 'Segue o aparelho';
  String get follow => 'Seguir o aparelho';
  String get followSays => 'Fica claro ou escuro junto com ele.';
  String get night => 'Quando ele estiver escuro, usar';
  String get dark => 'Escuro';
  String get blue => 'Azul';
  String get light => 'Claro';
  String get onlyHere => 'Vale só neste aparelho.';
}

class EmptyWords {
  const EmptyWords();
  String get label => 'Nenhuma conversa aberta';
  String waiting(String names, int n) =>
      (n > 2 ? '$n bots precisam de você.' : '$names ${_plural(n, 'precisa', 'precisam')} de você.');
  String chooseWaiting(int n) =>
      _plural(n, 'Abra a conversa para ver o pedido.', 'Escolha um deles para abrir a conversa.');
  String get choose => 'Escolha alguém na lista para conversar.';
  String working(String names, int n) => '$names ${_plural(n, 'está', 'estão')} trabalhando.';
  String open(String name) => 'Abrir a conversa com $name';
}

class AwayWords {
  const AwayWords();
  String since(String time) => 'Desde $time';
  String get dismiss => 'Dispensar o aviso';
  String counts(AwayKindKnown of, int n) => switch (of) {
    .messages => _count(n, 'mensagem', 'mensagens'),
    .requests => _count(n, 'pedido', 'pedidos'),
    .tasksFinished => _count(n, 'tarefa concluída', 'tarefas concluídas'),
    .failures => _count(n, 'falha', 'falhas'),
  };

  /// Kinds of event this build does not know.
  String others(int n) => _count(n, 'outro evento', 'outros eventos');
}

class ConversationWords {
  const ConversationWords();
  String get back => 'Voltar ao início';
  String messages(String name) => 'Mensagens com $name';
  String get toEnd => 'Ir para o fim da conversa';
  String get orInWords => 'Ou responda com suas palavras';

  /// The field's name, while what is written in it answers this question.
  String answerTo(String question) => 'Responder com suas palavras: $question';

  /// Over the field, while what is written in it answers a request. `bot` arrives isolated.
  String answering(String bot) => 'Resposta para $bot:';

  /// In the field, while a request waits and what is written does not answer it. The second is read
  /// aloud after the first.
  String get goesAsMessage => 'Vai como mensagem.';
  String get notAnAnswer => 'Nenhum pedido recebe este texto.';
  String get writeMessage => 'Escrever uma mensagem';

  /// The request that the text answered waits no more.
  String answerGone(String why) => '$why. O seu texto continua aqui.';

  /// After the owner tried to send it all the same, beside `sendAsMessage`.
  String get nothingSent => 'Nada foi enviado.';
  String get noLongerWaits => 'O pedido não espera mais resposta';
  String get questionChanged => 'A pergunta mudou';
  String get sendAsMessage => 'Enviar como mensagem';

  /// What arrived under the part of the conversation on screen. It goes there.
  ConversationNewsWords get news => const ConversationNewsWords();

  /// The field could not send the answer: another request was answered a moment ago.
  String get answerAgain => 'A resposta não saiu. O texto continua aqui: envie de novo em um instante.';
  String tooLongAnswer(String max) => 'Uma resposta vai até $max caracteres. O texto continua aqui para você encurtar.';
  String placeholder(String name) => 'Mensagem para $name';
  String get send => 'Enviar mensagem';
  String get sending => 'Enviando…';
  String split(int n) => 'Seu texto passou do tamanho de uma mensagem e vai em $n partes.';
  String get empty => 'Nenhuma mensagem ainda.';
  String get loading => 'Buscando as mensagens…';
  String get older => 'Ver mensagens anteriores';
  String notRead(String reason) => 'As mensagens não vieram. $reason';
  String notSent(String reason) => 'Não enviada. $reason';

  /// Why, of a message: its text stays in the conversation.
  String get noRoom => 'O espaço está cheio. O texto continua aqui para você enviar quando houver lugar.';
  String get retry => 'Tentar de novo';
  String get dismiss => 'Descartar';
  String get writing => 'Escrevendo…';

  /// What a screen reader calls the parts of a message that scroll by themselves.
  String get code => 'Código';
  String get table => 'Tabela';

  /// Over a patch that names no file.
  String get patch => 'Alterações';

  /// Also for a reason this build does not know, or that the service did not say.
  String get failed => 'Parou antes de terminar esta mensagem.';
  String failedWhy(FailureReasonKnown of) => switch (of) {
    .stopped => 'O bot parou de trabalhar.',
    .spaceFull => 'O espaço está cheio.',
    .tooLong => 'A mensagem passou do tamanho que o serviço aceita.',
    .unreadable => 'O serviço não conseguiu ler o que o bot escreveu.',
    .silent => 'O bot ficou tempo demais sem escrever.',
    .serviceRestarted => 'O serviço parou e começou de novo.',
  };
  String attachments(int n) => '${_count(n, 'anexo', 'anexos')} que esta versão ainda não abre';
  PictureWords get picture => const PictureWords();
  String get otherPerson => 'Outra pessoa';
  String get unknownBot => 'Bot desconhecido';
  String get unknownAuthor => 'Autor desconhecido';
  String said(String author, String text) => '$author: $text';
}

/// What a bot shows. Its words come from the bot, and stand for it wherever it is not seen.
class PictureWords {
  const PictureWords();
  String get add => 'Adicionar imagem';
  String get photos => 'Fotos';
  String get files => 'Arquivos';
  String get cancel => 'Cancelar';
  String get remove => 'Remover imagem';
  String get sent => 'Imagem enviada';
  String get preparing => 'Preparando imagem…';
  String get uploading => 'Enviando imagem';
  String get uploadFailed => 'A imagem não foi enviada. Tente enviar de novo.';
  String get cannotAdd => 'Não foi possível abrir a imagem. Escolha outra foto ou arquivo.';
  String get limit => 'Envie até 8 imagens por mensagem.';
  String get waiting => 'Há imagens demais esperando envio. Envie ou remova as de outras conversas.';
  String get changed => 'A mensagem mudou. Confira os destinatários e envie de novo.';
  String get coming => 'A imagem está vindo…';
  String get open => 'Abrir a imagem';
  String get close => 'Fechar a imagem';
  String get notHad => 'A imagem não veio.';
  String get broken => 'Este aparelho não conseguiu abrir a imagem.';
  String missing(FileMissingKnown of) => switch (of) {
    .notFound => 'O arquivo da imagem não está no computador, ou não pode ser lido.',
    .outside => 'O bot só pode mostrar arquivos da pasta dele.',
    .notShown => 'O arquivo não é uma imagem que dá para mostrar.',
    .tooLarge => 'A imagem é grande demais para mostrar.',
    .noRoom => 'Não há mais lugar para guardar imagens.',
    .removed => 'A imagem foi apagada junto com o bot.',
    .unavailable => 'O computador não entregou a imagem a tempo.',
  };

  /// Also for a reason this build does not know.
  String get missingUnknown => 'Não dá para mostrar a imagem.';

  /// In brackets after the words of a picture that a message only names.
  String get lost => 'imagem que não dá para mostrar';

  /// Under a message, in the page of before, which draws none.
  String notHere(int n) => '${_count(n, 'imagem', 'imagens')} que esta versão não mostra';
}

class ConversationNewsWords {
  const ConversationNewsWords();
  String get request => 'Chegou outro pedido';
  String get message => 'Chegou mensagem nova';
}

class ChannelWords {
  const ChannelWords();
  String get unnamed => 'Canal sem nome';
  String named(String name) => '#$name';
  String members(int n) => (n == 0 ? 'Só você' : 'Você e mais ${_count(n, 'bot', 'bots')}');
  String get here => 'Quem está aqui';
}

class RequestWords {
  const RequestWords();

  /// Before the name of the bot that asks.
  String get from => 'Pedido de';
  String get stopped => 'Tarefa interrompida';
  String machine(String name) => 'No computador $name';
  String says(String name) => '$name diz';
  String heading(RequestKindKnown of) => switch (of) {
    .runCommand => 'Posso rodar este comando?',
    .readFiles => 'Posso ler estes arquivos?',
    .changeFiles => 'Posso mudar estes arquivos?',
    .appPermission => 'Posso usar este app?',
    .appAccess => 'Posso acessar este app?',
    // A bot words the head of its own question: this is what stands in when it did not.
    .questions => unknownHeading,
  };

  /// A kind this build does not know, or that an older service does not say.
  String get unknownHeading => 'Preciso de uma decisão sua';
  String get loading => 'Buscando o pedido inteiro…';
  String notRead(String reason) => 'O pedido inteiro não veio. $reason';
  String get retry => 'Tentar de novo';
  String detail(String name) => 'O que $name pede, inteiro';
  String get readToEnd => 'Veja o pedido inteiro, do começo ao fim, para poder aprovar.';
  String get answerToEnd => 'Veja o pedido inteiro, do começo ao fim, para poder responder.';
  String get offline => 'Sem conexão. Para aprovar, o pedido precisa ser lido de novo quando ela voltar.';
  String get offlineReply => 'Sem conexão. Para responder, o pedido precisa ser lido de novo quando ela voltar.';
  String get command => 'Comando que vai rodar';
  String reads(int n) => _count(n, 'arquivo que vai ser lido', 'arquivos que vão ser lidos');
  String changes(int n) => _count(n, 'arquivo que vai mudar', 'arquivos que vão mudar');
  String lines(int added, int removed) =>
      '${_count(added, 'linha a mais', 'linhas a mais')}, ${_count(removed, 'linha a menos', 'linhas a menos')}';
  RequestClaimsWords get claims => const RequestClaimsWords();
  String get noApp => 'Não disse qual';
  String get unknownKind =>
      'Esta versão do FoldBots não conhece este tipo de pedido e não consegue mostrar tudo o que ele pede. Por isso você só pode recusar.';

  /// What each answer does, beside the conversation.
  RequestDoesWords get does => const RequestDoesWords();
  String approve(ApprovalKnown of) => switch (of) {
    .approveOnce => 'Aprovar',
    .approveForSession => 'Aprovar nesta sessão',
    .reply => 'Enviar resposta',
  };
  String refuse(RefusalKnown of) => switch (of) {
    .deny => 'Negar',
    .denyWithNote => 'Negar com um recado',
    .cancelTask => 'Cancelar a tarefa',
    .dismiss => 'Dispensar a pergunta',
  };
  String note(String name) => 'Recado para $name';
  String get sendNote => 'Negar e enviar o recado';
  String get noNote => 'Voltar às respostas';
  String get sending => 'Enviando sua resposta…';
  String get accepted => 'Respondido';

  /// On a request that arrived while the conversation was open.
  String get open => 'Abrir';
  String notAnswered(String reason) => 'Sua resposta não foi aceita. $reason';
  String get many => 'Escolha uma ou mais';
  String get one => 'Escolha uma';
  String get optional => 'Pode ficar sem resposta';
  String get clear => 'Limpar a escolha';
  String get recommended => 'Recomendada pelo bot';
  String get answers => 'Respostas';
  String get ownWords => 'Outra resposta…';

  /// Points the conversation's field at this letter.
  String get inWords => 'Responder com suas palavras';
  String ownWordsLabel(String question) => 'Outra resposta para: $question';
  String get mustAnswer => 'Falta responder esta pergunta.';
}

class RequestClaimsWords {
  const RequestClaimsWords();
  String get directory => 'Pasta';
  String get destination => 'Destino';
  String get reason => 'Motivo';
  String get app => 'App';
  String get use => 'O que quer fazer';
  String get access => 'O que quer acessar';
}

class RequestDoesWords {
  const RequestDoesWords();
  String get approveOnce => 'Libera só este pedido.';
  String get approveForSession => 'Libera este e os iguais até o bot terminar esta sessão.';
  String get reply => 'Manda o que você escolheu ou escreveu.';
  String get deny => 'O bot não faz, e segue sem isso.';
  String get denyWithNote => 'O bot não faz, e lê o seu recado.';
  String get cancelTask => 'O bot para a tarefa inteira.';
  String get dismiss => 'O bot segue sem a sua resposta.';
}

class ConfirmWords {
  const ConfirmWords();

  /// What the control says then. As short as this, it leaves the buttons in the rows they were in.
  String asks(String says) => '$says?';

  /// Read out with it.
  String again(String does) => 'Confirma mais uma vez. $does';

  /// Read out when it no longer asks.
  String get withdrawn => 'Sem a confirmação, nada foi feito.';
  String get discardDoes => 'O texto some e não volta.';
  String get reloadDoes => 'O que você escreveu e não enviou some.';
  String get awayDoes => 'Ele não volta.';
}

class RefusedWords {
  const RefusedWords();
  String get steadying => 'A conversa acabou de mudar. Os botões voltam em um segundo.';
  String get notTaken => 'Sua resposta não saiu. Tente de novo em um instante.';
}

class EndedWords {
  const EndedWords();
  String get here => 'Respondido';
  String get elsewhere => 'Respondido em outro aparelho';
  String get outside => 'Respondido fora do FoldBots';

  /// What the owner answered, when the words themselves are not known here.
  String? answer(RequestAnswerKnown of) => switch (of) {
    .approveOnce => 'Aprovar',
    .approveForSession => 'Aprovar nesta sessão',
    .reply => null,
    .deny => 'Negar',
    .denyWithNote => 'Negar com um recado',
    .cancelTask => 'Cancelar a tarefa',
    .dismiss => 'Dispensar a pergunta',
  };
  String get expired => 'O prazo do pedido acabou';
  String get withdrawn => 'O bot retirou o pedido';
  String get taskCancelled => 'A tarefa foi cancelada';
  String get unknown => 'O pedido terminou de um jeito que esta versão não conhece';
  String get missed => 'O pedido terminou enquanto você estava sem conexão';
}

class StoppedWords {
  const StoppedWords();
  String get title => 'A tarefa parou antes do fim';
  String get next => 'Escreva abaixo o que fazer agora.';
}

class BotWords {
  const BotWords();
  String details(String name) => 'Sobre $name';
  String get unnamed => 'Bot sem nome';
  String get waiting => 'Espera sua resposta';
  String get request => 'Este pedido';
  String get answers => 'O que cada resposta faz';
  String get channels => 'Nos canais';
}

class ProfileWords {
  const ProfileWords();
  String get close => 'Fechar perfil';
  String get folder => 'Pasta';
  String get state => 'Estado';
  String get favorite => 'Favorito';
  String get yes => 'Sim';
  String get no => 'Não';
}

class EditBotWords {
  const EditBotWords();

  /// Of the notices of its folder. This device cannot dismiss its own.
  String get noticesFull => 'Há avisos demais deste bot esperando. Dispense alguns em outro aparelho.';
  String title(String bot) => 'Editar $bot';

  /// The pencil of a conversation.
  String open(String bot) => 'Editar $bot';
  String isWorking(String name) => '$name está trabalhando.';
  String get whatWaits => 'O que está com cadeado espera o trabalho terminar. O resto muda na hora.';

  /// In a row with a lock, of what the owner chose there before.
  String get setAside => 'O que você escolheu aqui fica de lado até lá. O resto você já pode salvar.';
  String get keepAsIs => 'Manter como está';
  String locked(String name) => '$name está trabalhando. Isto só muda com o trabalho terminado ou em pausa.';
  String get pauseNow => 'Pausar agora';
  String get works => 'Trabalho';
  String get thisBot => 'Este bot';
  EditBotFolderWords get folder => const EditBotFolderWords();
  String get save => 'Salvar';
  String get saving => 'Salvando';
  String get discard => 'Descartar';
  String get confirmDiscard => 'Confirmar: descartar';
  String get saved => 'Salvo.';
  String get savedRest => 'Salvo. O que está com cadeado continua de lado.';
  String startsOver(String name) => 'Salvo. $name começa do zero na pasta nova.';
  String get discarded => 'Voltou ao que era.';
  String get notSaved => 'As mudanças não foram salvas.';
  String get failed => 'Nada mudou. O que você preencheu continua aqui.';
  String get isItOn => 'Veja se o computador está ligado e tente de novo.';

  /// The answer was lost with the connection, and the computer may still be at it.
  String get notKnownYet => 'A conexão caiu antes da resposta. Ainda não dá para saber se mudou.';
  String get neverKnown => 'A conexão caiu antes da resposta, e não deu para saber se mudou.';
  String get checkFirst => 'O que você preencheu continua aqui. Confira o bot antes de salvar de novo.';

  /// Of a bot whose page is not on screen.
  EditBotAwayWords get away => const EditBotAwayWords();
  EditBotPauseWords get pause => const EditBotPauseWords();
  EditBotResumeWords get resume => const EditBotResumeWords();
  String paused(String name) => '$name está em pausa.';
  String resumed(String name) => '$name voltou.';
  String nothingChanged(String why) => 'Nada mudou. $why';
  EditBotRemoveWords get remove => const EditBotRemoveWords();
}

class EditBotFolderWords {
  const EditBotFolderWords();
  String get name => 'Pasta no computador';
  String forgets(String name) =>
      'Se você trocar a pasta, $name esquece o que vocês conversaram. Os arquivos ficam onde estão.';
  String get ownNotice => 'Seus outros aparelhos mostram um aviso sobre esta pasta. Só um deles pode dispensá-lo.';
  String get change => 'Trocar a pasta';
  String willForget(String name) => '$name vai esquecer o que vocês conversaram.';
  String get noWayBack => 'Voltar para a pasta antiga não traz a memória de volta.';
  String get stays =>
      'As conversas continuam no app, para você ler. Os arquivos da pasta antiga ficam onde estão, e nada é copiado para a nova.';
  String get another => 'Escolher outra';
  String get keep => 'Manter a pasta de antes';
  String get confirm => 'Confirmar: trocar a pasta';
  String get now => 'A pasta de agora';
  String get isNew => 'Esta pasta ainda não existe. Ela será criada quando você salvar.';
}

class EditBotAwayWords {
  const EditBotAwayWords();
  String notSaved(String name, String why) => 'As mudanças de $name não foram salvas. $why';
  String neverKnown(String name) => 'Não deu para saber se $name mudou. Confira antes de tentar de novo.';
  String notRemoved(String name, String why) => '$name não saiu. $why';

  /// Another device removed it with changes on the page.
  String left(String name) => '$name saiu do app. As mudanças que você fazia não foram salvas.';
}

class EditBotPauseWords {
  const EditBotPauseWords();
  String get name => 'Pausar';
  String get says => 'Não começa nada até você retomar.';
  String get atWork => 'Para agora. O que já foi feito fica na pasta.';
}

class EditBotResumeWords {
  const EditBotResumeWords();
  String get name => 'Retomar';
  String get says => 'Volta a trabalhar e lê o que você escreveu.';
}

class EditBotRemoveWords {
  const EditBotRemoveWords();
  String get name => 'Remover';
  String get says => 'Sai do app. A pasta fica.';
  String get goes => 'Sai';
  String get stays => 'Fica';
  String get theBot => 'O bot, a memória dele e as rotinas que você deu a ele.';

  /// `channels`: "#a e #b".
  String leavesChannels(String channels, int n) => 'Também sai ${_plural(n, 'do canal', 'dos canais')} $channels.';
  String get endsWork => 'O trabalho de agora para.';
  String get theFolder => 'A pasta, com todos os arquivos.';
  String get theTalk => 'A conversa, só para leitura.';
  String ask(String name) => 'Remover $name';
  String done(String name) => '$name saiu. A conversa ficou para leitura.';
  String get notKnownYet => 'A conexão caiu antes da resposta. Ainda não dá para saber se o bot saiu.';
}

class RowMenuWords {
  const RowMenuWords();
  String get open => 'Abrir a conversa';
  String get edit => 'Editar';
}

class HeldWords {
  const HeldWords();
  String get paused => 'Em pausa. O que você escrever espera.';
  String get full => 'Já são 256 mensagens esperando, o máximo. Retome para enviar mais.';
  String get fullAndAway =>
      'Já são 256 mensagens esperando, o máximo. O computador não responde. Quando ele voltar, elas seguem.';

  /// Neither the pause nor the computer lets them go by itself.
  String get fullPausedAndAway =>
      'Já são 256 mensagens esperando, o máximo. O computador não responde. Elas seguem quando ele voltar e você retomar.';
  String get fullNoFolder =>
      'Já são 256 mensagens esperando, o máximo. Elas seguem quando a pasta voltar ou você escolher outra.';
  String get notSent => 'A mensagem não foi enviada. O texto continua aqui.';

  /// The app does not know what they wait for.
  String get tooMany => 'Já há mensagens demais esperando este bot. O texto continua aqui.';
}

class RemovedBotWords {
  const RemovedBotWords();
  String get sign => 'Removido';
  String on(String day) => 'Removido $day';
  String left(String name, String day) => '$name saiu do app $day. A conversa ficou só para leitura.';
  String get unsent => 'Você escreveu isto e não enviou:';
}

class NoFolderWords {
  const NoFolderWords();
  String get hint => 'Sem pasta no computador';
  String get situation => 'Sem pasta';
  String get head => 'Pasta';
  String says(String name) => '$name está sem pasta.';

  /// Its path comes between the two.
  String get was => 'A pasta';
  String get gone => 'foi apagada, movida ou mudou de nome no computador.';
  String then(String name) =>
      'Se você a colocar de volta no mesmo lugar, o trabalho continua. Em outra pasta, $name esquece o que vocês conversaram.';
  String get choose => 'Escolher outra pasta';

  /// Said when the owner writes to it.
  String get waits => 'Sua mensagem espera a pasta.';
}

class SilentWords {
  const SilentWords();
  String get hint => 'Ainda sem resposta';
  String get head => 'Sem resposta';
  String says(String name) => '$name ainda não respondeu.';
  String get why => 'Pode ser só demora. Mas o Claude do computador também pode ter saído da sua conta.';
  List<String> steps(String name) => [
    'No computador, abra o Claude Code e mande uma mensagem.',
    'Se ele pedir, entre na sua conta.',
    'Volte aqui e escreva de novo para $name.',
  ];
}

class PauseThemWords {
  const PauseThemWords();
  String one(String name) => 'Pausar $name';
  String all(int n) => 'Pausar os $n bots';
  String get says => 'O que já começou para agora.';
  String onePaused(String name) => '$name está em pausa';
  String get allPaused => 'Os bots estão em pausa';
  String get then => 'Nada começa até você retomar.';
}

class ChannelPageWords {
  const ChannelPageWords();
  String get title => 'Novo canal';
  String edit(String channel) => 'Editar $channel';
  String get make => 'Criar canal';
  String get making => 'Criando';
  String get save => 'Salvar';
  String get saving => 'Salvando';
  String get saved => 'Canal salvo.';
  String get reset => 'Descartar';
  String get wasReset => 'Voltou ao que era.';
  String get lost => 'As mudanças não foram salvas.';
  String get removing => 'Apagando';
  String removed(String channel) => '$channel foi apagado.';
  String get preview => 'Como aparece no início';
  String get name => 'Nome';
  String get placeholder => '#nome';
  String get nobody => 'Ninguém ainda';
  String more(int n) => 'mais $n';
  ChannelPageMembersWords get members => const ChannelPageMembersWords();
  ChannelPageMissingWords get missing => const ChannelPageMissingWords();
  String taken(String channel) => 'Já existe um canal chamado $channel. Escolha outro nome.';

  /// Fewer than two bots in the space. `only`: the one that is there.
  ChannelPageFewWords get few => const ChannelPageFewWords();
  ChannelPageLimitWords get limit => const ChannelPageLimitWords();

  /// The service did not do what was asked.
  ChannelPageFailedWords get failed => const ChannelPageFailedWords();

  /// The same, after the owner left the page.
  ChannelPageAwayWords get away => const ChannelPageAwayWords();
  ChannelPageRemovalWords get removal => const ChannelPageRemovalWords();

  /// In a channel where nothing was said yet.
  String reads(String names, int n) => '$names ${_plural(n, 'lê', 'leem')} o que você escrever aqui.';
}

class ChannelPageMembersWords {
  const ChannelPageMembersWords();
  String get title => 'Quem participa';
  String count(int n, int max) => '$n de $max';
  String get full => 'São oito bots, o máximo. Para colocar outro, tire um.';
}

class ChannelPageMissingWords {
  const ChannelPageMissingWords();
  String get both => 'Falta o nome e pelo menos dois bots.';
  String get name => 'Falta o nome.';
  String bots(int n) => (n == 1 ? 'Escolha mais um bot.' : 'Escolha pelo menos dois bots.');
}

class ChannelPageFewWords {
  const ChannelPageFewWords();
  String get head => 'Canal';
  String get says => 'Um canal junta dois bots ou mais.';
  String what(String? only) =>
      (only == null ? 'Por enquanto nenhum bot está aqui.' : 'Por enquanto só $only está aqui.');
  String make(int n) => (n == 1 ? 'Crie outro bot e volte.' : 'Crie dois e volte.');
}

class ChannelPageLimitWords {
  const ChannelPageLimitWords();
  String get head => 'Sem lugar';
  String get says => 'Bots e canais já somam 100, o máximo.';
  String get what => 'Contam os de todos os espaços. Apague um canal ou remova um bot que você não usa mais.';
  String get go => 'Ver o início';
}

class ChannelPageFailedWords {
  const ChannelPageFailedWords();
  String get notMade => 'O canal não foi criado, e o que você preencheu continua aqui.';
  String get notSaved => 'As mudanças não foram salvas, e continuam aqui.';
  String get makeRoom => 'Apague um canal ou remova um bot que você não usa mais. Depois, tente de novo.';
  String get gone => 'Um destes bots não está mais aqui.';
  String get channelGone => 'Este canal não está mais aqui.';
  String get channelOrBotGone => 'Este canal, ou um destes bots, não está mais aqui.';
  String get notOffered => 'Este serviço não cria nem muda canais agora.';
}

class ChannelPageAwayWords {
  const ChannelPageAwayWords();
  String notMade(String channel, String why) => '$channel não foi criado. $why';
  String notSaved(String channel, String why) => 'As mudanças de $channel não foram salvas. $why';
  String notRemoved(String channel, String why) => '$channel não foi apagado. $why';
}

class ChannelPageRemovalWords {
  const ChannelPageRemovalWords();
  String get title => 'Este canal';
  String get name => 'Apagar o canal';
  String get says => 'A conversa some. Os bots ficam.';
  String get goes => 'Sai';
  String get goesWhat => 'O canal e toda a conversa dele. Não dá para trazer de volta.';
  String get stays => 'Fica';
  String staysWhat(int n) => (n == 1
      ? 'O bot, com a pasta e a conversa dele com você.'
      : 'Os $n bots, com as pastas e as conversas deles com você.');
  String remove(String channel) => 'Apagar $channel';
  String get confirm => 'Confirmar: apagar';
  String get again => 'Tentar de novo: apagar';
  String get cancel => 'Cancelar';
  String failed(String why) => 'O canal não foi apagado. $why';
}
