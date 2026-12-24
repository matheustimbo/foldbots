import '../generated/keys.g.dart';
import '../generated/look.g.dart';
import '../generated/motion.g.dart';

// Pure triggers from the study, for the app's composer and clock: what the owner does becomes a
// reaction or a modifier. The app decides when to call them; the avatar only plays the result.

/// Latin, Greek and Cyrillic small letters with marks, and each without them. Dart has no Unicode
/// normalization of its own.
const _marked =
    'àáâãäåçèéêëìíîïñòóôõöùúûüýÿāăąćĉċčďēĕėęěĝğġģĥĩīĭįĵķĺļľńņňōŏőŕŗřśŝşšţťũūŭůűųŵŷźżž'
    'ơưǎǐǒǔǖǘǚǜǟǡǣǧǩǫǭǯǰǵǹǻǽǿȁȃȅȇȉȋȍȏȑȓȕȗșțȟȧȩȫȭȯȱȳʹΐάέήίΰϊϋόύώϓϔйѐёѓїќѝўѷӂӑӓӗӛӝӟӣӥӧӫ'
    'ӭӯӱӳӵӹḁḃḅḇḉḋḍḏḑḓḕḗḙḛḝḟḡḣḥḧḩḫḭḯḱḳḵḷḹḻḽḿṁṃṅṇṉṋṍṏṑṓṕṗṙṛṝṟṡṣṥṧṩṫṭṯṱṳṵṷṹṻṽṿẁẃẅẇẉẋẍẏẑẓ'
    'ẕẖẗẘẙẛạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹἀἁἂἃἄἅἆἇἐἑἒἓἔἕἠἡἢἣἤἥἦἧἰἱἲἳἴἵἶ'
    'ἷὀὁὂὃὄὅὐὑὒὓὔὕὖὗὠὡὢὣὤὥὦὧὰάὲέὴήὶίὸόὺύὼώᾀᾁᾂᾃᾄᾅᾆᾇᾐᾑᾒᾓᾔᾕᾖᾗᾠᾡᾢᾣᾤᾥᾦᾧᾰᾱᾲᾳᾴᾶᾷιῂῃῄῆῇῐῑῒΐῖῗ'
    'ῠῡῢΰῤῥῦῧῲῳῴῶῷ';
const _plain =
    'aaaaaaceeeeiiiinooooouuuuyyaaaccccdeeeeegggghiiiijklllnnnooorrrssssttuuuuuuwyzzz'
    'ouaiouuuuuaaægkooʒjgnaæøaaeeiioorruusthaeooooyʹιαεηιυιυουωϒϒиеегікиуѵжааеәжзииоө'
    'эууучыabbbcdddddeeeeefghhhhhiikkkllllmmmnnnnoooopprrrrsssssttttuuuuuvvwwwwwxxyzz'
    'zhtwyſaaaaaaaaaaaaeeeeeeeeiioooooooooooouuuuuuuyyyyααααααααεεεεεεηηηηηηηηιιιιιιι'
    'ιοοοοοουυυυυυυυωωωωωωωωααεεηηιιοουυωωααααααααηηηηηηηηωωωωωωωωαααααααιηηηηηιιιιιι'
    'υυυυρρυυωωωωω';

final _bases = {
  for (var i = 0; i < _marked.length; i++) _marked.codeUnitAt(i): _plain.codeUnitAt(i),
};
final _marks = RegExp(r'\p{Mn}', unicode: true);
final _notLetters = RegExp(r'[^\p{L}]', unicode: true);
final _mention = RegExp(r'@(\p{L}+)$', unicode: true);
final _thanks = RegExp(r'\b(obrigad[oa]|valeu|brigad[oa])\b');

/// Small letters with no marks.
String _fold(String s) => String.fromCharCodes(
  s.toLowerCase().replaceAll(_marks, '').codeUnits.map((unit) => _bases[unit] ?? unit),
);

/// Five or more letters, all capitals.
bool isShouting(String text) {
  final letters = text.replaceAll(_notLetters, '');
  return letters.length >= 5 &&
      letters == letters.toUpperCase() &&
      letters != letters.toLowerCase();
}

bool isLongPaste(String pasted) => pasted.length > 180;

bool isThanks(String message) => _thanks.hasMatch(_fold(message));

/// Names whose start the owner is typing after an @ at the end of the field.
List<String> mentionedNames(String text, Iterable<String> names) {
  final typed = _mention.firstMatch(text)?[1];
  if (typed == null) return const [];
  final query = _fold(typed);
  return [
    for (final name in names)
      if (_fold(name).startsWith(query)) name,
  ];
}

/// What to remember of the composer between edits.
typedef ComposerMemory = ({String text, bool shouted});

const ComposerMemory emptyComposer = (text: '', shouted: false);

/// The reactions one edit of the field plays, and what to remember for the next edit.
({List<FoldieReaction> reactions, ComposerMemory memory}) composerEdit(
  ComposerMemory before,
  String text,
) {
  final shouts = !before.shouted && isShouting(text);
  final erased = before.text.length >= 4 && text.isEmpty;
  return (
    reactions: [if (shouts) FoldieReaction.allCaps, if (erased) FoldieReaction.erasedAll],
    memory: (text: text, shouted: !erased && (before.shouted || shouts)),
  );
}

enum BoredomStage { none, seek, drowsy, asleep }

/// How bored an idle bot is after this long without interaction. The demo clock runs in seconds.
BoredomStage boredom(Duration idle, FoldieTemperament temperament, {bool demo = false}) {
  final (seek, drowsy, asleep) = demo ? boredomDemo : boredomApp;
  final ms = idle.inMilliseconds / temperaments[temperament.index].patience;
  if (ms > asleep) return BoredomStage.asleep;
  if (ms > drowsy) return BoredomStage.drowsy;
  if (ms > seek) return BoredomStage.seek;
  return BoredomStage.none;
}
