import 'generated/keys.g.dart';
import 'generated/look.g.dart';

typedef StateWords = ({String name, String trigger, String reduced});
typedef ActionWords = ({String name, String does, String trigger});

/// Every sentence of the package that a person reads or hears.
class FoldieStrings {
  const FoldieStrings({
    required this.states,
    required this.reactions,
    required this.modifiers,
    required this.temperaments,
    required this.shapes,
    required this.paints,
    required this.eyes,
    required this.mouths,
    required this.cheeks,
    required this.partTitles,
    required this.label,
    required this.unnamed,
    required this.stack,
    required this.more,
    required this.moreLabel,
  });

  /// By [FoldieState.index]: its name, when it shows, and how reduced motion holds it.
  final List<StateWords> states;

  /// By [FoldieReaction.index].
  final List<ActionWords> reactions;

  /// By [FoldieModifier.index].
  final List<ActionWords> modifiers;

  /// By [FoldieTemperament.index].
  final List<({String name, String phrase})> temperaments;

  /// By [FoldieShape.index], and so on for each part of the look.
  final List<String> shapes;
  final List<String> paints;
  final List<String> eyes;
  final List<String> mouths;
  final List<String> cheeks;
  final ({String shape, String paint, String temperament, String eyes, String mouth, String cheek})
  partTitles;

  /// What an avatar reads as.
  final String Function(String name, String state) label;

  /// What a label reads for a bot with no name.
  final String unnamed;

  /// The channel strip read as one group: each shown bot with its state.
  final String Function(List<({String name, String state})> bots) stack;

  /// The visible +N, as text.
  final String Function(int count) more;

  /// What +N reads: the exact count of the bots not shown.
  final String Function(int count) moreLabel;
}

String _label(String name, String state) => '$name, $state';
String _stack(List<({String name, String state})> bots) =>
    'Bots em atividade: ${bots.map((b) => _label(b.name, b.state)).join('; ')}';
String _more(int count) => count > 99 ? '99+' : '+$count';
String _moreLabel(int count) => count == 1 ? 'e mais 1 bot' : 'e mais $count bots';

/// The words of packages/foldies/src/strings.pt-BR.ts.
const ptBR = FoldieStrings(
  states: [
    // idle
    (
      name: 'Livre',
      trigger: 'A conversa não tem turno em andamento: o bot está à disposição.',
      reduced: 'Olhos abertos e dobra pequena, na cor do bot.',
    ),
    // thinking
    (
      name: 'Pensando',
      trigger: 'O turno começou e chegam só trechos de raciocínio do modelo: nenhum comando nem texto ainda.',
      reduced: 'Olhar para cima e para o lado, sem balanço.',
    ),
    // working
    (
      name: 'Trabalhando',
      trigger: 'Uma ferramenta está rodando: comando no terminal, edição de arquivo, busca.',
      reduced: 'Olhar para baixo e dobra média parada.',
    ),
    // writing
    (
      name: 'Escrevendo',
      trigger:
          'O texto da resposta está chegando em pedaços (streaming da mensagem do assistente).',
      reduced: 'Olhar para baixo e boca entreaberta, sem fala.',
    ),
    // awaitingApproval
    (
      name: 'Espera sua aprovação',
      trigger: 'Há um pedido de permissão aberto: o bot quer rodar um comando ou mudar arquivos e espera seu sim.',
      reduced: 'Dobra verde-limão bem aberta e olhos maiores, sem pulo.',
    ),
    // asking
    (
      name: 'Faz uma pergunta',
      trigger: 'O bot pediu uma resposta sua (pedido de entrada, como uma pergunta com opções).',
      reduced: 'Dobra verde-limão bem aberta e olhos maiores, sem pulo.',
    ),
    // done
    (
      name: 'Concluiu',
      trigger: 'O turno terminou sem erro e você ainda não abriu a conversa.',
      reduced: 'Olhos felizes e dobra verde, sem salto.',
    ),
    // paused
    (
      name: 'Em pausa ou sem conexão',
      trigger: 'Você pausou o bot, ou a máquina dele saiu do ar (sessão parada ou ambiente desconectado).',
      reduced: 'Corpo cinza e olhos fechados.',
    ),
    // error
    (
      name: 'Erro',
      trigger:
          'O turno falhou: erro do provedor, comando que derrubou a sessão ou falha ao iniciar.',
      reduced: 'Olhos caídos e dobra vermelha, sem encolher.',
    ),
    // rateLimited
    (
      name: 'Na fila do limite',
      trigger: 'O provedor respondeu com limite de uso e o bot espera o horário da nova tentativa.',
      reduced: 'Olhos semicerrados para o lado e dobra quase fechada.',
    ),
  ],
  reactions: [
    // arrive
    (
      name: 'Chegada do ponteiro',
      does: 'Estica 7% para cima, arregala os olhos e levanta a dobra.',
      trigger: 'O ponteiro ou o dedo entra num raio de 0,9 × o tamanho do bot. Na lista, entrar na linha.',
    ),
    // arriveShy
    (
      name: 'Chegada (tímida)',
      does: 'Olha para você e desvia o olhar.',
      trigger: 'Chegada do ponteiro num bot tímido.',
    ),
    // tap
    (
      name: 'Toque',
      does: 'Amassa, aperta os olhos e quica.',
      trigger: 'Toque ou clique curto no bot (menos de 480 ms, sem arrastar).',
    ),
    // dizzy
    (
      name: 'Tontura',
      does: 'Aperta os olhos, balança até parar e faz cara de poucos amigos.',
      trigger: 'Vários toques em 1,2 s (3 a 6, conforme o temperamento), ou sacudir o celular.',
    ),
    // shakeOff
    (
      name: 'Solta do carinho',
      does: 'Chacoalha como quem se arruma.',
      trigger: 'Fim do toque longo.',
    ),
    // released
    (
      name: 'Solto do arrasto',
      does: 'Volta para o lugar balançando como gelatina e pisca.',
      trigger: 'Soltar o bot depois de arrastar.',
    ),
    // typingPause
    (
      name: 'Parou de digitar',
      does: 'Inclina a cabeça e entreabre a boca, como quem diz "hm?".',
      trigger: 'Você para de digitar por 0,9 s com texto no campo.',
    ),
    // received
    (
      name: 'Recebeu a mensagem',
      does: 'Segura a bolha com um amasso e abre a dobra.',
      trigger: 'A bolha da mensagem enviada chega até o bot.',
    ),
    // seek
    (
      name: 'Procura você',
      does: 'Olha para um lado, para o outro, e mexe a dobra.',
      trigger: 'Bot livre sem nenhuma interação por 12 s na demonstração (2 min no app).',
    ),
    // wake
    (
      name: 'Acorda',
      does: 'Arregala os olhos, dá um pulinho e levanta a dobra.',
      trigger: 'Qualquer interação com um bot sonolento ou dormindo.',
    ),
    // allCaps
    (
      name: 'Escreveu em maiúsculas',
      does: 'Recua assustado, arregala os olhos e levanta a dobra.',
      trigger: 'Cinco ou mais letras, todas maiúsculas, na mensagem.',
    ),
    // erasedAll
    (
      name: 'Apagou tudo',
      does: 'Segue o cursor até o começo, pisca e dá de ombros.',
      trigger: 'O campo ia com quatro ou mais letras e ficou vazio.',
    ),
    // pastedLong
    (
      name: 'Colou texto longo',
      does: 'Afunda com o peso, arregala os olhos e abre a boca. Avisa que o contexto vai crescer.',
      trigger: 'Colar mais de 180 caracteres no campo.',
    ),
    // attached
    (
      name: 'Anexou arquivo',
      does: 'Abre a dobra como um bolso e olha para o clipe.',
      trigger: 'Tocar no clipe ou soltar um arquivo.',
    ),
    // stroke
    (
      name: 'Cafuné',
      does: 'Dá um pulinho para encostar no dedo.',
      trigger: 'Depois do toque longo, deslize 26 px para um lado e volte pelo menos 26 px.',
    ),
    // thanked
    (
      name: 'Agradecimento',
      does: 'Fecha os olhos sorrindo e dá um pulinho.',
      trigger: 'Mensagem enviada com obrigado, obrigada, valeu ou brigado.',
    ),
    // mentioned
    (
      name: 'Chamado com @',
      does: 'O bot chamado levanta a dobra, dá um pulinho e olha para o campo. Os outros não se mexem.',
      trigger: 'Você digita @ e o começo do nome do bot.',
    ),
    // approved
    (
      name: 'Você aprovou',
      does: 'Pula alto com olhos felizes e a dobra vira para Trabalhando.',
      trigger: 'Você aprova o pedido do bot.',
    ),
    // declined
    (
      name: 'Você recusou',
      does: 'Acena que entendeu, baixa um pouco e volta a Livre. Sem drama.',
      trigger: 'Você recusa o pedido do bot.',
    ),
    // failedAgain
    (
      name: 'Falhou de novo',
      does: 'Encolhe uma vez, mais que no primeiro erro; depois abre os olhos e olha para você (veja Pede ajuda).',
      trigger: 'Segundo turno seguido que termina em erro.',
    ),
    // streak
    (
      name: 'Três seguidas',
      does: 'Dá uma cambalhota.',
      trigger: 'Terceira tarefa concluída em seguida, sem erro, na mesma hora.',
    ),
    // sendsNote
    (
      name: 'Manda um recado',
      does: 'O remetente levanta a dobra e um papelzinho voa até o destinatário.',
      trigger: 'Um bot manda mensagem para outro.',
    ),
    // calledInChannel
    (
      name: 'Mencionado num canal',
      does: 'Levanta a dobra, dá um pulinho e olha para cima, para o lado de onde veio.',
      trigger: 'Alguém chama o bot num canal.',
    ),
    // wokeByRoutine
    (
      name: 'Acordado às 3h por rotina',
      does: 'Abre um olho, boceja, se espreguiça, se chacoalha e vai trabalhar.',
      trigger: 'Uma rotina agendada começa enquanto o bot dorme.',
    ),
    // reconnected
    (
      name: 'A máquina voltou',
      does: 'Recupera a cor, se chacoalha como quem sai da chuva e arregala os olhos.',
      trigger: 'O ambiente do bot volta depois de cair.',
    ),
    // welcomeBack
    (
      name: 'Você voltou depois de horas',
      does: 'O bot em destaque pula e sorri; na lista, só quem tem novidade levanta a dobra, um depois do outro.',
      trigger: 'Abrir o app depois de mais de 4 h fora.',
    ),
    // hasNews
    (
      name: 'Tenho novidade',
      does: 'Levanta a dobra e sobe um pouco, em fila, 110 ms um depois do outro.',
      trigger: 'Ao voltar ao app ou puxar para atualizar, bots com algo novo.',
    ),
    // noticesNeighbour
    (
      name: 'Repara no vizinho',
      does: 'Um olha para o outro, o outro devolve, os dois desviam.',
      trigger: 'Dois bots livres lado a lado se olham.',
    ),
  ],
  modifiers: [
    // typing
    (
      name: 'Olha o que você escreve',
      does: 'Inclina o rosto para baixo e os olhos seguem o cursor enquanto o texto cresce.',
      trigger: 'Você digita no campo.',
    ),
    // petting
    (
      name: 'Toque longo (carinho)',
      does: 'Fecha os olhos sorrindo e se inclina até 6° na direção do dedo, embalando.',
      trigger: 'Segurar o dedo no bot por 480 ms sem arrastar.',
    ),
    // pettingMelt
    (
      name: 'Toque longo (calmo)',
      does: 'Derrete: fecha os olhos de sono e esparrama.',
      trigger: 'Toque longo num bot calmo.',
    ),
    // pettingGiggle
    (
      name: 'Toque longo (agitado)',
      does: 'Ri: treme rápido de boca aberta, como quem sente cócegas.',
      trigger: 'Toque longo num bot agitado.',
    ),
    // dragged
    (
      name: 'Arrastado',
      does: 'Vai junto com o dedo até 34 unidades, com resistência de elástico, estica na direção do movimento e abre a boca.',
      trigger: 'Segurar e arrastar o bot.',
    ),
    // drowsy
    (
      name: 'Sonolento',
      does: 'Pálpebras pela metade e cabeceia devagar de vez em quando.',
      trigger: 'Bot livre sem interação por 30 s na demonstração (15 min no app).',
    ),
    // asleep
    (
      name: 'Dormindo',
      does: 'Fecha os olhos, respira devagar e solta zz.',
      trigger: 'Bot livre sem interação por 50 s na demonstração (40 min no app).',
    ),
    // forgotten
    (
      name: 'Pedido esquecido',
      does: 'Para de pular a cada 4,6 s; segura a dobra mais aberta e pula baixinho a cada 8 s. Espera com calma em vez de insistir.',
      trigger: 'Pedido de aprovação aberto há mais de 20 min.',
    ),
    // longTask
    (
      name: 'Tarefa que se arrasta',
      does: 'A dobra levanta e baixa mais devagar e as pálpebras pesam.',
      trigger: 'Um comando roda há mais de 10 min.',
    ),
    // asksForHelp
    (
      name: 'Pede ajuda',
      does: 'Troca os olhos caídos por olhos abertos e grandes que olham para você, com a boca triste.',
      trigger: 'Duas falhas seguidas.',
    ),
    // contextFull
    (
      name: 'Contexto quase cheio',
      does: 'Fica estufado: mais largo, dobra que abre menos e cara de aperto.',
      trigger: 'A conversa passou de 85% da janela de contexto do modelo.',
    ),
  ],
  temperaments: [
    // calm
    (name: 'Calmo', phrase: 'Quica devagar e relaxa com carinho.'),
    // shy
    (name: 'Tímido', phrase: 'Desvia o olhar ao ver você.'),
    // lively
    (name: 'Agitado', phrase: 'Quica alto e ri com cócegas.'),
    // curious
    (name: 'Curioso', phrase: 'Se inclina para ver o que você digita.'),
  ],
  shapes: ['Folha', 'Seixo', 'Arco', 'Tenda', 'Pipa', 'Orelhas', 'Gota', 'Pão'],
  paints: [
    'Íris',
    'Pêssego',
    'Menta',
    'Céu',
    'Folha',
    'Sol',
    'Pitanga',
    'Areia',
    'Ardósia',
    'Gelo',
  ],
  eyes: ['Ponto', 'Oval', 'Traço', 'Meia-lua', 'Bloco', 'Largo'],
  mouths: ['Nenhuma', 'Reta', 'Sorriso', 'Canto', 'Bolinha', 'Séria'],
  cheeks: ['Nada', 'Óculos', 'Sobrancelha', 'Vinco', 'Faixa', 'Pinta'],
  partTitles: (
    shape: 'Forma',
    paint: 'Cor',
    temperament: 'Temperamento',
    eyes: 'Olhos',
    mouth: 'Boca',
    cheek: 'Extra',
  ),
  label: _label,
  unnamed: 'Bot sem nome',
  stack: _stack,
  more: _more,
  moreLabel: _moreLabel,
);
