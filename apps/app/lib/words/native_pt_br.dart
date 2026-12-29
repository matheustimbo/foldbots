/// The sentences that only an app says, and never a page: how it takes a link, and where it keeps what the link gave. They
/// are apart from `pt_br.dart`, which has the words of the React app and no other.
class NativeWords {
  const NativeWords();
  String get link => 'Link para entrar';
  String get paste => 'Cole aqui o link para este aparelho entrar.';
  String get pasteButton => 'Colar';
  String get nothingToPaste => 'Nenhum texto copiado para colar.';
  String get goOn => 'Continuar';

  /// Under what a device that was in says while nothing answers it.
  String get anotherLink => 'Entrar com outro link';

  /// Over the address that the link leads to.
  String get leadsTo => 'Este link leva a este endereço:';
  String get onlyYours => 'Continue só se é o endereço do seu FoldBots.';
  String get notALink => 'Isto não é um link para entrar. Copie o link de novo, do começo ao fim.';

  String get shutHead => 'Não deu para abrir';
  String get shutSays => 'Este aparelho não abriu o lugar onde guarda a sua entrada no FoldBots.';
  String get shutHint => 'Nada foi apagado. Veja se o aparelho está desbloqueado e tente de novo.';

  String get noPlaceHead => 'Sem lugar seguro';
  String get noPlaceSays => 'Este aparelho não tem onde guardar com segurança a sua entrada no FoldBots.';
  String get noPlaceHint => 'Ele entra com um link, mas vai precisar de outro cada vez que o FoldBots abrir.';

  /// On Linux, where there may be one.
  String get noKeyring => 'Para não precisar, ative um chaveiro no sistema, como o do GNOME ou o KWallet.';

  /// On the page of updates, over what is about the computer that runs FoldBots, and over what is about this app.
  String get updateServer => 'Servidor';
  String get updateApp => 'App';
  String get store => 'TestFlight';
  String get appComes => 'O app se atualiza pelo TestFlight.';
  String get appHint => 'Lá você vê se há uma versão nova e instala. O FoldBots não sabe disso daqui.';
  String get openStore => 'Abrir o TestFlight';
  String get storeShut => 'Não deu para abrir o TestFlight. Veja se ele está instalado neste aparelho.';

  String get notKeptSays => 'Este aparelho não guardou o que identifica ele.';
  String get notKeptHint => 'O link já foi usado. Faça outro em um aparelho que já entrou e tente de novo.';

  /// Shows and hides the names in the bar of the places.
  String get placeNames => 'Nomes dos lugares';
}

const nativeWords = NativeWords();
