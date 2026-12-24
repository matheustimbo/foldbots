import 'package:foldbots_client_contract/foldbots_client_contract.dart';

/// Text a bot or the service chooses, made safe to place among the app's own words.
///
/// The characters a reader may not see, as the inside of a regular expression's class. The same set as
/// `INVISIBLE` in `apps/web/src/ui/invisible.ts`, which a script writes from the Unicode tables; the
/// test holds the two together.
const invisible =
    r'\u{0}-\u{1F}\u{7F}-\u{A0}\u{AD}\u{34F}\u{600}-\u{605}'
    r'\u{61C}\u{6DD}\u{70F}\u{890}-\u{891}\u{8E2}'
    r'\u{115F}-\u{1160}\u{1680}\u{17B4}-\u{17B5}\u{180B}-\u{180F}\u{2000}-\u{200F}'
    r'\u{2028}-\u{202F}\u{205F}-\u{206F}\u{2800}\u{3000}\u{3164}'
    r'\u{FE00}-\u{FE0F}\u{FEFF}\u{FFA0}\u{FFF0}-\u{FFFB}\u{110BD}'
    r'\u{110CD}\u{13430}-\u{1343F}\u{13441}-\u{13442}\u{16FE4}\u{1BCA0}-\u{1BCA3}'
    r'\u{1D159}\u{1D173}-\u{1D17A}\u{E0000}-\u{E0FFF}';

/// An emoji whose joiners and variation selectors are part of the picture. Dart has no `\p{RGI_Emoji}`:
/// this takes the shape of one, with a joiner only between two pictures, a selector only after a
/// character that has both forms, and the hidden letters of a flag only for the three flags that have
/// them. What it lets through that Unicode does not list hides nothing: each part of it is drawn.
const _part =
    r'(?:\p{Emoji_Presentation}\u{FE0F}?|\p{Emoji_Modifier_Base}\p{Emoji_Modifier}|(?![0-9#*])\p{Emoji}\u{FE0F})';
const _england = r'\u{E0065}\u{E006E}\u{E0067}';
const _scotland = r'\u{E0073}\u{E0063}\u{E0074}';
const _wales = r'\u{E0077}\u{E006C}\u{E0073}';
const _emoji =
    '(?:'
    '\\u{1F3F4}\\u{E0067}\\u{E0062}(?:$_england|$_scotland|$_wales)\\u{E007F}'
    r'|\p{Regional_Indicator}\p{Regional_Indicator}'
    r'|[0-9#*]\u{FE0F}\u{20E3}'
    '|$_part(?:\\u{200D}(?:$_part|\\p{Extended_Pictographic}))*'
    ')';

/// An emoji, or a character a reader may not see. Spaces of other widths are ordinary in prose.
final _emojiOrHidden = RegExp('($_emoji)|(?!\\p{Zs})[$invisible]', unicode: true);
final _hiddenOrSpace = RegExp('[$invisible]', unicode: true);
final _spaces = RegExp(r'\s+', unicode: true);

String _written(String character) => '\\u{${character.runes.first.toRadixString(16).toUpperCase()}}';

/// A name as the app shows it: one line, with no character a reader may not see, so a name cannot
/// reorder the app's sentence around it or hide part of itself. Two names that differ only in such
/// characters show the same, as two equal names do. Empty when nothing visible is left.
String displayName(String name) =>
    name.replaceAllMapped(_emojiOrHidden, (match) => match[1] ?? ' ').replaceAll(_spaces, ' ').trim();

/// What a request says, whole, as the contract asks: each character that could hide or reorder the
/// rest is written out, as `\u{202E}`. Only what is inside an emoji stays as it is.
String inFull(String text) => text.replaceAllMapped(_emojiOrHidden, (match) => match[1] ?? _written(match[0]!));

/// A command or a path: every character a reader may not see is written out, in an emoji too, and any
/// space but the common one.
String exactly(String text) => text.replaceAllMapped(_hiddenOrSpace, (match) => _written(match[0]!));

/// Wraps a name placed inside one of the app's sentences in a first-strong isolate, so that its
/// direction cannot leak into the sentence.
String isolate(String text) => '\u2068$text\u2069';

/// A bot in one of the app's sentences: by what it does, or by its name.
String calledBy(Bot bot) => bot.job ?? bot.name;

/// A bot in a label read aloud: what it does and its name.
String spokenName(Bot bot) => bot.job == null ? bot.name : '${bot.job}, ${bot.name}';
