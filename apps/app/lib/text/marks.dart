import 'address.dart';
import 'names.dart';
import 'plain.g.dart';

// What a bot writes, read as Markdown. A port of `apps/web/src/ui/marks.ts`, and `test/text/marks.json` holds the two to
// the same reading. A bot is a confined program that chooses this text, so the reading gives data and never markup:
// there is no block or piece for HTML, an image of the web is a link, one of the computer is its words (the service takes
// out those that can be shown before the text comes here), a link holds only an `http:` or `https:` address as a browser
// would go to it, and what is not a mark stays as its characters. The time it takes follows the length of the text: no
// search goes over the same characters more than a fixed number of times.

sealed class Piece {
  const Piece();
}

/// Text drawn in one way.
final class Run extends Piece {
  const Run(this.text, {this.code = false, this.bold = false, this.italic = false, this.struck = false});
  final String text;
  final bool code;
  final bool bold;
  final bool italic;
  final bool struck;

  bool get _isBare => !code && !bold && !italic && !struck;

  /// Two codes side by side stay two.
  bool _joins(Run other) =>
      !code && !other.code && bold == other.bold && italic == other.italic && struck == other.struck;
}

final class Link extends Piece {
  const Link(this.to, this.words);

  /// The whole address, in the ASCII of the URL standard.
  final String to;
  final List<Run> words;
}

/// A picture that is not on the web, and that the service did not take out of the text: nobody can show it.
final class Lost extends Piece {
  const Lost(this.words);

  /// They stand for it, and are never empty.
  final List<Run> words;
}

sealed class Block {
  const Block();
}

final class Paragraph extends Block {
  const Paragraph(this.pieces);
  final List<Piece> pieces;
}

final class Heading extends Block {
  const Heading(this.pieces);
  final List<Piece> pieces;
}

final class CodeBlock extends Block {
  const CodeBlock(this.text, {this.isPatch = false});
  final String text;

  /// The bot says that its lines are what went and what came.
  final bool isPatch;
}

final class Quote extends Block {
  const Quote(this.blocks);
  final List<Block> blocks;
}

final class Listing extends Block {
  const Listing(this.items);
  final List<Item> items;
}

final class Item {
  const Item(this.number, this.blocks);

  /// As the bot wrote it, or null in a list with no numbers.
  final int? number;
  final List<Block> blocks;
}

enum CellAlign { start, center, end }

final class Grid extends Block {
  const Grid({required this.align, required this.head, required this.rows});
  final List<CellAlign?> align;
  final List<List<Piece>> head;

  /// A row has the cells it was written with, more or fewer than the head.
  final List<List<List<Piece>>> rows;
}

final class Rule extends Block {
  const Rule();
}

/// Quotes and lists inside one another. Deeper marks are characters.
const _depthMax = 4;

/// The most of a link's words that stays on screen with its address after it, in a cell or a deep list of a small window
/// too. A wide letter counts as two.
const _wordsMax = 60;

/// What ends a paragraph for the order of text (class B of the bidirectional algorithm), and with it every isolate. The
/// app's isolates start again only after a "\n".
final _paragraphEnd = RegExp(r'\r\n?|[\x1C-\x1E\x85\u2029]');
final _unseen = RegExp('[\\s$invisible]+', unicode: true);
final _nothingSeen = RegExp('^[\\s$invisible]*\$', unicode: true);
final _blanks = RegExp(r'\s+');

/// A text whose lines all end in the one way.
String inLines(String text) => text.replaceAll(_paragraphEnd, '\n');

/// The blocks of a text, or null when nothing in it is a mark. [writing]: more of it is on its way, so what is open at
/// its end is taken as something that will close. Give it [settled] text then.
List<Block>? readMarks(String text, {required bool writing}) => MarkReader().read(text, writing: writing);

/// Reads a text that grows, and reads again only what its new end may have changed: a block that is over stays the same
/// object, so that what draws it need not draw it again.
final class MarkReader {
  /// The lines of the blocks that nothing after them changes any more, each with its end, and those blocks.
  String _done = '';
  final _blocks = <Block>[];
  bool _marked = false;

  List<Block>? read(String text, {required bool writing}) {
    final said = inLines(text);
    if (!said.startsWith(_done)) {
      _done = '';
      _blocks.clear();
      _marked = false;
    }
    final lines = said.substring(_done.length).split('\n');
    final starts = <int>[];
    final read = _readBlocks([for (final line in lines) _tidy(line)], 0, writing, starts);
    final all = [..._blocks, ...read];
    final marked = _marked || _isMarked(read, lines);
    // How a block ends is told by the lines before the second one after it, and those are whole.
    final over = read.length - 2;
    if (over > 0) {
      final whole = lines.sublist(0, starts[over]);
      _marked = _marked || _isMarked(read.sublist(0, over), whole);
      _done = '$_done${whole.join('\n')}\n';
      _blocks.addAll(read.take(over));
    }
    return marked ? all : null;
  }

  static bool _isMarked(List<Block> blocks, List<String> lines) {
    final plain = StringBuffer();
    for (final block in blocks) {
      if (block case Paragraph(pieces: [final Run run]) when run._isBare) {
        plain.write(run.text);
      } else {
        return true;
      }
    }
    return _bare(plain.toString()) != _bare(lines.join('\n'));
  }
}

String _bare(String text) => text.replaceAll(_blanks, '');

String _at(String text, int at) => at >= 0 && at < text.length ? text[at] : '';

final _onlyMarks = RegExp(r'^(?:[-+#*_~`>|: \t]+|[0-9]{1,3})$');

/// A text still being written, without the marks at its very end: the next piece says what they are. So an asterisk does
/// not show and go, and a line of marks alone, or of a number that may count an item, does not take a shape it then
/// leaves.
String settled(String text) {
  var end = text.length;
  while (end > 0 && '*_~`'.contains(text[end - 1])) {
    end--;
  }
  final line = end == 0 ? 0 : text.lastIndexOf('\n', end - 1) + 1;
  return text.substring(0, end > 0 && _onlyMarks.hasMatch(text.substring(line, end)) ? line : end);
}

/// The words of a text, for a reader who hears it: no marks, and the address of each link.
String spokenWords(String text) {
  final blocks = readMarks(text, writing: false);
  if (blocks == null) return text;
  return _wordsOf(blocks, (link) {
    final (:words, :address, far: _) = linkShown(link);
    return words == null ? address : '${_joined(words)} ($address)';
  });
}

final _linkCut = RegExp(r'!?\[([^[\]]*)(?:\](?:\([^\s()]*)?)?$');

/// The words of a text on one line, for a list. [cut]: it is only the start of the text, so its end may be half a mark. A
/// link is its words.
String shortWords(String text, {required bool cut}) {
  final start = cut ? settled(text).replaceFirstMapped(_linkCut, (match) => match[1]!) : text;
  final blocks = readMarks(start, writing: cut);
  final words = blocks == null
      ? start
      : _wordsOf(blocks, (link) {
          final (:words, :address, far: _) = linkShown(link);
          return words == null ? address : _joined(words);
        });
  // A text that is only marks, as a rule is, shows as they are.
  return closed(inLines(words.trim().isEmpty ? start : words).replaceAll(_blanks, ' ').trim());
}

String _joined(List<Run> runs) => [for (final run in runs) run.text].join();

String _wordsOf(List<Block> blocks, String Function(Link link) link) {
  String pieces(List<Piece> of) => [
    for (final piece in of)
      switch (piece) {
        Run(:final text) => text,
        Link() => link(piece),
        Lost(:final words) => _joined(words),
      },
  ].join();
  String words(Block block) => switch (block) {
    Paragraph(pieces: final of) || Heading(pieces: final of) => pieces(of),
    CodeBlock(:final text) => text,
    Quote(:final blocks) => blocks.map(words).join('\n'),
    Listing(:final items) => [
      for (final Item(:number, :blocks) in items) '${number == null ? '' : '$number. '}${blocks.map(words).join('\n')}',
    ].join('\n'),
    Grid(:final head, :final rows) => [head, ...rows].map((row) => row.map(pieces).join(', ')).join('\n'),
    Rule() => '',
  };
  return blocks.map(words).join('\n');
}

final _isolates = RegExp('[\u2066-\u2069\n]');

/// A text without the U+2069 that ends no isolate of its own. It would be taken as the end of the isolate around the
/// text, which is the app's, and what comes after could then be reordered. A new line ends every isolate.
String closed(String text) {
  var open = 0;
  return text.replaceAllMapped(_isolates, (match) {
    final c = match[0]!;
    if (c == '\u2069') return open > 0 && open-- > 0 ? c : '';
    open = c == '\n' ? 0 : open + 1;
    return c;
  });
}

/// What is shown of a link. Its address always is. Its words are beside it, and are left out when they are the address,
/// or hold another one that could be taken for it. `far`: they are so long that they could be on screen without the
/// address, so they are no part of what the owner follows.
({List<Run>? words, String address, bool far}) linkShown(Link link) {
  final Link(:to, :words) = link;
  final all = _joined(words);
  final said = all.trim();
  if (_isAddress(said, to)) return (words: null, address: said, far: false);
  return (words: _nothingSeen.hasMatch(said) || _readsAsAddress(said) ? null : words, address: to, far: _isWide(all));
}

final _addressLike = RegExp(
  r'://|https?[^\p{L}\p{N}]{2}|www[^\p{L}\p{N}]|(?<=[\p{L}\p{N}])\.\p{L}{2,}[/\u2044\u2215\u29F8]',
  caseSensitive: false,
  unicode: true,
);

/// Whether a reader could take these words for an address: with a scheme, with `www`, or a host and a path. The name of a
/// file, or of a host alone, is none.
bool _readsAsAddress(String said) => _addressLike.hasMatch(_plain(said).replaceAll(_unseen, ''));

/// [text] with a plain letter, digit or point in place of each character that Unicode takes for one.
String _plain(String text) {
  if (text.codeUnits.every((c) => c < 0x80)) return text;
  final out = StringBuffer();
  for (final c in text.runes) {
    if (_plainOne[c] case final one?) {
      out.writeCharCode(one);
    } else {
      out.write(plainJoined[c] ?? String.fromCharCode(c));
    }
  }
  return out.toString();
}

final _plainOne = {
  for (var i = 0; i < plainRuns.length; i += 3)
    for (var n = 0; n < plainRuns[i + 1]; n++) plainRuns[i] + n: plainRuns[i + 2] + n,
};

/// Letters some fonts draw wider than a small window: ligatures of whole sentences, cuneiform, long dashes.
final _widest = RegExp(r'[\u2E3A\u2E3B\uFDF0-\uFDFD\u{12000}-\u{1254F}]', unicode: true);

bool _isWide(String said) =>
    _widest.hasMatch(said) || said.runes.fold(0, (sum, c) => sum + (c < 0x2000 ? 1 : 2)) > _wordsMax;

/// The same characters, but for the slash a browser adds after a host.
bool _isAddress(String said, String to) => said == to || '$said/' == to;

// Blocks

final _leading = RegExp(r'^[ \t]+');

/// A line with spaces for the tabs before its text.
String _tidy(String line) => line.replaceFirstMapped(_leading, (blank) => blank[0]!.replaceAll('\t', '    '));

/// Whether a line holds nothing a reader sees.
bool _isBlank(String line) => _nothingSeen.hasMatch(line);
bool _isSpace(String text) => text.trim().isEmpty;
int _indentOf(String line) => line.length - line.trimLeft().length;
String _outdent(String line, int by) {
  final indent = _indentOf(line);
  return line.substring(by < indent ? by : indent);
}

final _rule = RegExp(r'^(?:\*{3,}|-{3,}|_{3,})$');
final _heading = RegExp(r'^ {0,3}#{1,6} +([^ ].*)$', dotAll: true);
final _quote = RegExp('^ {0,3}>');
final _quoteMark = RegExp('^ {0,3}> ?');

bool _isRule(String line) => _rule.hasMatch(line.replaceAll(' ', ''));
String? _headingOf(String line) => _heading.firstMatch(line)?[1];
bool _isQuote(String line) => _quote.hasMatch(line);

/// `said`: what follows the mark, when it is more than the name of a language.
typedef _Fence = ({String mark, int indent, String said, bool isPatch});

final _fence = RegExp(r'^( {0,3})(`{3,}|~{3,})(.*)$', dotAll: true);
const _patches = {'diff', 'patch'};
final _language = RegExp(r'^[\w+#.-]{0,20}$');

_Fence? _fenceOf(String line) {
  final found = _fence.firstMatch(line);
  if (found == null) return null;
  final (mark, rest) = (found[2]!, found[3]!);
  if (mark.startsWith('`') && rest.contains('`')) return null;
  final said = rest.trim();
  return (
    mark: mark,
    indent: found[1]!.length,
    said: _language.hasMatch(said) ? '' : said,
    isPatch: _patches.contains(said.toLowerCase()),
  );
}

bool _closes(String line, _Fence fence) {
  final end = line.trim();
  return end.length >= fence.mark.length && _indentOf(line) < 4 && end == fence.mark[0] * end.length;
}

typedef _Marker = ({int indent, int? number, String rest});

final _marker = RegExp(r'^( *)(?:[-*+]|([0-9]{1,3})[.)])(?: (.*))?$', dotAll: true);

_Marker? _markerOf(String line) {
  final found = _marker.firstMatch(line);
  if (found == null || _isRule(line)) return null;
  final number = found[2];
  return (
    indent: found[1]!.length,
    number: number == null ? null : int.parse(number),
    rest: (found[3] ?? '').trimLeft(),
  );
}

/// [open]: a text still being written ends with the last of these lines. The line each block starts at goes to [starts].
List<Block> _readBlocks(List<String> lines, int depth, bool open, [List<int>? starts]) {
  final blocks = <Block>[];
  for (var at = 0; at < lines.length;) {
    if (_isBlank(lines[at])) {
      at++;
      continue;
    }
    starts?.add(at);
    final (block, next) =
        _readFence(lines, at) ??
        _readLine(lines, at, open) ??
        _readInside(lines, at, depth, open) ??
        _readTable(lines, at, open) ??
        _readIndented(lines, at) ??
        _readParagraph(lines, at, depth, open);
    blocks.add(block);
    at = next;
  }
  return blocks;
}

// Each of these gives the block that starts at a line and the line after it, or null when it is not there.

(Block, int)? _readFence(List<String> lines, int at) {
  final fence = _fenceOf(lines[at]);
  if (fence == null) return null;
  var end = at + 1;
  while (end < lines.length && !_closes(lines[end], fence)) {
    end++;
  }
  final inside = [for (final line in lines.getRange(at + 1, end)) _outdent(line, fence.indent)];
  return (CodeBlock([if (fence.said.isNotEmpty) fence.said, ...inside].join('\n'), isPatch: fence.isPatch), end + 1);
}

(Block, int)? _readLine(List<String> lines, int at, bool open) {
  final line = lines[at];
  if (_headingOf(line) case final heading?) {
    return (Heading(_readPieces(_withoutClosing(heading.trimRight()), open: open && at == lines.length - 1)), at + 1);
  }
  return _isRule(line) && _indentOf(line) < 4 ? (const Rule(), at + 1) : null;
}

/// `## Title ##` closes with as many as it likes.
String _withoutClosing(String heading) {
  var end = heading.length;
  while (_at(heading, end - 1) == '#') {
    end--;
  }
  return _at(heading, end - 1) == ' ' ? heading.substring(0, end).trimRight() : heading;
}

(Block, int)? _readInside(List<String> lines, int at, int depth, bool open) {
  if (depth == _depthMax) return null;
  if (_isQuote(lines[at])) {
    var end = at;
    while (end < lines.length && _isQuote(lines[end])) {
      end++;
    }
    final inside = [for (final line in lines.getRange(at, end)) _tidy(line.replaceFirst(_quoteMark, ''))];
    return (Quote(_readBlocks(inside, depth + 1, open && end == lines.length)), end);
  }
  final first = _markerOf(lines[at]);
  if (first == null) return null;
  final items = <Item>[];
  var next = at;
  for (
    _Marker? marker = first;
    marker != null && marker.indent < first.indent + 2 && (marker.number == null) == (first.number == null);
    marker = next < lines.length ? _markerOf(lines[next]) : null
  ) {
    final (inside, end) = _insideItem(lines, next, marker);
    items.add(Item(marker.number, _readBlocks(inside, depth + 1, open && end == lines.length)));
    next = end;
  }
  return (Listing(items), next);
}

/// The lines of an item: those set in from its marker, by as little as two spaces, and all of a code it opens.
(List<String>, int) _insideItem(List<String> lines, int at, _Marker marker) {
  var fence = _fenceOf(marker.rest);
  var end = at + 1;
  int? strip;
  String within(String line) => strip == null ? line.trimLeft() : _outdent(line, strip);
  for (var next = end; next < lines.length; next++) {
    final line = lines[next];
    if (fence != null) {
      if (_closes(within(line), fence)) fence = null;
    } else if (_isBlank(line)) {
      continue;
    } else {
      final indent = _indentOf(line);
      if (indent < marker.indent + 2) break;
      if (strip == null || indent < strip) strip = indent;
      fence = _fenceOf(within(line));
    }
    end = next + 1;
  }
  // Blank lines go with the item, and the next one may follow them.
  while (end < lines.length && _isBlank(lines[end])) {
    end++;
  }
  return ([marker.rest, for (final line in lines.getRange(at + 1, end)) within(line)], end);
}

(Block, int)? _readIndented(List<String> lines, int at) {
  if (_indentOf(lines[at]) < 4) return null;
  var end = at;
  for (var next = at; next < lines.length; next++) {
    if (_isBlank(lines[next])) continue;
    if (_indentOf(lines[next]) < 4) break;
    end = next + 1;
  }
  return (CodeBlock([for (final line in lines.getRange(at, end)) _outdent(line, 4)].join('\n')), end);
}

final _bar = RegExp(r'(?<!\\)\|');
final _underHead = RegExp(r'^[ |:-]+$');
final _alignMark = RegExp(r'^:?-+:?$');

/// The cells of a line, split at each `|` that has no backslash before it.
List<String> _cellsOf(String line) {
  final cells = [for (final cell in line.trim().split(_bar)) cell.replaceAll(r'\|', '|').trim()];
  final from = cells.first.isEmpty ? 1 : 0;
  final to = cells.length > from && cells.last.isEmpty ? cells.length - 1 : cells.length;
  return cells.sublist(from, to);
}

/// Whether a table starts at a line: its head and the line under it. `coming`: that line is not written yet.
({bool coming, List<String> head, List<String> marks})? _tableAt(List<String> lines, int at, bool open) {
  final line = lines[at];
  if (!line.contains('|')) return null;
  final under = at + 1 < lines.length ? lines[at + 1] : '';
  // While it is written, a line that starts with "|" is the head of a table before the line under it comes.
  final coming = open && line.trimLeft().startsWith('|') && at + 2 >= lines.length && under.isEmpty;
  if (coming) return (coming: true, head: _cellsOf(line), marks: const []);
  if (!under.contains('|') || !_underHead.hasMatch(under)) return null;
  final head = _cellsOf(line);
  final marks = _cellsOf(under);
  return marks.length == head.length && marks.every(_alignMark.hasMatch)
      ? (coming: false, head: head, marks: marks)
      : null;
}

(Block, int)? _readTable(List<String> lines, int at, bool open) {
  final table = _tableAt(lines, at, open);
  if (table == null) return null;
  final from = at + 2 < lines.length ? at + 2 : lines.length;
  var end = from;
  while (end < lines.length && lines[end].contains('|') && !_startsBlock(lines[end])) {
    end++;
  }
  List<List<Piece>> row(List<String> cells, {required bool last}) => [
    for (final (i, cell) in cells.indexed) _readPieces(cell, open: last && i == cells.length - 1),
  ];
  return (
    Grid(
      align: [
        for (final mark in table.marks)
          switch ((mark.startsWith(':'), mark.endsWith(':'))) {
            (true, true) => CellAlign.center,
            (false, true) => CellAlign.end,
            (true, false) => CellAlign.start,
            (false, false) => null,
          },
      ],
      head: row(table.head, last: table.coming),
      rows: [
        for (var i = from; i < end; i++) row(_cellsOf(lines[i]), last: open && end == lines.length && i == end - 1),
      ],
    ),
    end,
  );
}

/// Whether a line starts a block of its own right after a paragraph. A number does only when it is the first of a list.
bool _startsBlock(String line, {bool open = false}) {
  if (_fenceOf(line) != null || _headingOf(line) != null || _isRule(line) || _isQuote(line)) return true;
  final marker = _markerOf(line);
  return marker != null && (marker.number ?? 1) == 1 && (open || !_isBlank(marker.rest));
}

(Block, int) _readParagraph(List<String> lines, int at, int depth, bool open) {
  var end = at + 1;
  bool goesOn() {
    if (end >= lines.length || _isBlank(lines[end])) return false;
    if (depth == _depthMax) return true;
    return !_startsBlock(lines[end], open: open && end == lines.length - 1) && _tableAt(lines, end, open) == null;
  }

  while (goesOn()) {
    end++;
  }
  return (Paragraph(_readPieces(lines.getRange(at, end).join('\n'), open: open && end == lines.length)), end);
}

// Pieces of a line

/// What a line is made of before its marks are paired.
sealed class _Token {}

final class _Said extends _Token {
  _Said(this.piece);
  final Piece piece;
}

/// A run of one mark: one, two or three of `*` or `_`, or two of `~`.
final class _Mark extends _Token {
  _Mark(this.mark, this.count, {required this.opens, required this.closes}) : left = count;
  final String mark;
  final int count;
  final bool opens;
  final bool closes;

  /// How many of it have no pair, and are characters.
  int left;
}

final _special = RegExp(r'[\\`*_~\]<]|!?\[|https?://', caseSensitive: false);
final _scheme = RegExp('^https?://', caseSensitive: false);
final _word = RegExp(r'^[\p{L}\p{N}]', unicode: true);
const _escaped = '*_~`[]#>|!';

bool _isWord(String c) => _word.hasMatch(c);

/// The run of one character that starts at [from].
String _runAt(String text, int from) {
  var end = from + 1;
  while (end < text.length && text[end] == text[from]) {
    end++;
  }
  return text.substring(from, end);
}

/// [open]: a text still being written ends here.
List<Piece> _readPieces(String text, {required bool open}) {
  final tokens = <_Token>[];
  // Where each "[" that has no "]" yet is in the tokens.
  final brackets = <int>[];
  final closing = _closingTicks(text);
  var at = 0;
  void say(String said) => tokens.add(_Said(Run(said)));
  while (at < text.length) {
    final found = _special.allMatches(text, at).firstOrNull;
    final from = found?.start ?? text.length;
    if (from > at) say(text.substring(at, from));
    if (found == null) break;
    final sign = found[0]!;
    at = found.end;
    switch (sign) {
      case r'\':
        final next = _at(text, at);
        if (next.isNotEmpty && _escaped.contains(next)) {
          say(next);
          at++;
        } else if (next != '\n') {
          say(sign);
        }
      case '`':
        final ticks = _runAt(text, from);
        at = from + ticks.length;
        final end = closing[from] ?? (open ? text.length : null);
        if (end == null) {
          say(ticks);
        } else {
          tokens.add(_Said(Run(_unpadded(text.substring(at, end)), code: true)));
          at = end + ticks.length < text.length ? end + ticks.length : text.length;
        }
      case '*' || '_' || '~':
        final run = _runAt(text, from);
        at = from + run.length;
        if (sign == '~' ? run.length == 2 : run.length <= 3) {
          tokens.add(_markOf(text, sign, from, run.length));
        } else {
          say(run);
        }
      case '[' || '![':
        brackets.add(tokens.length);
        say(sign);
      case ']':
        final start = brackets.isEmpty ? null : brackets.removeLast();
        final raw = start == null || _at(text, at) != '(' ? null : _destination(text, at + 1);
        final to = raw == null ? null : webAddress(raw);
        final isPicture = start != null && tokens[start] is _Said && _isPicture(tokens[start] as _Said);
        if (raw == null || to == null && !isPicture) {
          say(sign);
          break;
        }
        // What is between the brackets is of the link, which is on one line and holds no other.
        final inside = _dress(tokens.sublist(start! + 1), open: false);
        final words = [
          for (final piece in inside)
            ...switch (piece) {
              Link(:final words) || Lost(:final words) => words,
              Run() => [_dressed(piece, piece.text.replaceAll('\n', ' '))],
            },
        ];
        tokens
          ..length = start
          ..add(
            _Said(
              to != null ? Link(to, words) : Lost(_nothingSeen.hasMatch(_joined(words)) ? [Run(_fileOf(raw))] : words),
            ),
          );
        brackets.clear();
        at += raw.length + 2;
      case '<':
        final raw = _written(text, at);
        final to = _scheme.hasMatch(raw) && _at(text, at + raw.length) == '>' ? webAddress(raw) : null;
        if (to == null) {
          say(sign);
        } else {
          tokens.add(_Said(_linkOf(raw, to)));
          at += raw.length + 1;
        }
      default:
        final raw = _written(text, from);
        final address = _withoutPoint(raw);
        // Its end is not known while the text ends with it.
        final whole = !(open && from + raw.length == text.length) && !_isWord(_at(text, from - 1));
        final to = whole ? webAddress(address) : null;
        if (to == null) {
          say(raw);
          at = from + raw.length;
        } else {
          tokens.add(_Said(_linkOf(address, to)));
          at = from + address.length;
        }
    }
  }
  return _dress(tokens, open: open);
}

bool _isPicture(_Said said) => switch (said.piece) {
  Run(text: '![') => true,
  _ => false,
};

final _isData = RegExp('^data:', caseSensitive: false);

/// The name of the file at a path, for a picture with no words. The bytes themselves have none.
String _fileOf(String path) {
  final name = _isData.hasMatch(path) ? '' : path.split('/').last;
  return _nothingSeen.hasMatch(name) ? 'image' : name;
}

Link _linkOf(String raw, String to) => Link(to, [Run(_isAddress(raw, to) ? raw : to)]);

final _ticks = RegExp('`+');

/// For each run of backticks that opens a code, where the next one of the same length is.
Map<int, int> _closingTicks(String text) {
  final closing = <int, int>{};
  final next = <int, int>{};
  for (final run in _ticks.allMatches(text).toList().reversed) {
    final length = run.end - run.start;
    if (next[length] case final after?) closing[run.start] = after;
    next[length] = run.start;
  }
  return closing;
}

/// One space on each side lets a code start or end with a backtick.
String _unpadded(String code) =>
    code.startsWith(' ') && code.endsWith(' ') && !_isSpace(code) ? code.substring(1, code.length - 1) : code;

_Mark _markOf(String text, String mark, int from, int count) {
  final before = _at(text, from - 1);
  final after = _at(text, from + count);
  // One asterisk or any underscore between letters is part of a word or a sum: 2*3*4, a_long_name.
  final loose = mark != '_' && count > 1;
  return _Mark(
    mark,
    count,
    opens: !_isSpace(after) && (loose || !_isWord(before)),
    closes: !_isSpace(before) && (loose || !_isWord(after)),
  );
}

final _addressEnd = RegExp(r'[\s<>[\]"`]');

/// The characters of an address from [from] on: up to a blank or a mark that is never in one.
String _written(String text, int from) {
  final end = _addressEnd.allMatches(text, from).firstOrNull?.start ?? text.length;
  return text.substring(from, end);
}

/// An address in a sentence, without the point or the bracket that ends the sentence.
String _withoutPoint(String raw) {
  var extra = ')'.allMatches(raw).length - '('.allMatches(raw).length;
  var end = raw.length;
  for (; end > 0; end--) {
    final last = raw[end - 1];
    if (last == ')' && extra > 0) {
      extra--;
    } else if (!'.,;:!?\'*_~\u2019\u201D\u00BB\u2026'.contains(last)) {
      break;
    }
  }
  return raw.substring(0, end);
}

/// What is inside `(…)` after the words of a link, whose own round brackets come in pairs.
String? _destination(String text, int from) {
  final raw = _written(text, from);
  var depth = 0;
  for (var end = 0; end < raw.length; end++) {
    if (raw[end] == '(') {
      depth++;
    } else if (raw[end] == ')' && depth-- == 0) {
      return raw.substring(0, end);
    }
  }
  return null;
}

enum _Style { bold, italic, struck }

/// Pairs the marks, and gives the text of each piece its styles. A mark with no pair is its characters.
List<Piece> _dress(List<_Token> tokens, {required bool open}) {
  // The marks that wait for their pair: a place in the tokens for each, by the mark and its length.
  final waiting = <String, List<int>>{};
  // What starts, above zero, or ends, below it, at each token.
  final steps = <int, Map<_Style, int>>{};
  void step(_Style style, int at, int by) {
    final here = steps[at] ??= {};
    here[style] = (here[style] ?? 0) + by;
  }

  void pair(String mark, int size, int from, int to) {
    final style = mark == '~'
        ? _Style.struck
        : size == 2
        ? _Style.bold
        : _Style.italic;
    step(style, from, 1);
    step(style, to, -1);
    for (final end in [from, to]) {
      if (end < tokens.length) (tokens[end] as _Mark).left -= size;
    }
  }

  for (final (at, token) in tokens.indexed) {
    if (token is! _Mark) continue;
    token.left = token.count;
    for (final size in token.count == 3 ? const [1, 2] : [token.count]) {
      final opened = waiting[token.mark * size] ??= [];
      if (token.closes && opened.isNotEmpty) {
        pair(token.mark, size, opened.removeLast(), at);
      } else if (token.opens) {
        opened.add(at);
      }
    }
  }
  if (open) {
    waiting.forEach((kind, opened) {
      for (final from in opened) {
        pair(kind[0], kind.length, from, tokens.length);
      }
    });
  }

  final pieces = <Piece>[];
  // The text of a run that goes on over many tokens is joined once.
  final said = StringBuffer();
  Run? run;
  void end() {
    if (run case final last?) pieces.add(_dressed(last, said.toString()));
    said.clear();
    run = null;
  }

  final depth = {for (final style in _Style.values) style: 0};
  for (final (at, token) in tokens.indexed) {
    steps[at]?.forEach((style, by) => depth[style] = depth[style]! + by);
    Run styled(Run of) => Run(
      of.text,
      code: of.code,
      bold: of.bold || depth[_Style.bold]! > 0,
      italic: of.italic || depth[_Style.italic]! > 0,
      struck: of.struck || depth[_Style.struck]! > 0,
    );
    final piece = switch (token) {
      _Mark(:final mark, :final left) => Run(mark * left),
      _Said(:final piece) => piece,
    };
    switch (piece) {
      case Link(:final to, :final words):
        end();
        pieces.add(Link(to, [for (final run in words) styled(run)]));
      case Lost(:final words):
        end();
        pieces.add(Lost([for (final run in words) styled(run)]));
      case Run():
        final now = styled(piece);
        if (run case final last? when last._joins(now)) {
          said.write(now.text);
        } else if (now.text.isNotEmpty) {
          end();
          run = now;
          said.write(now.text);
        }
    }
  }
  end();
  return pieces;
}

/// [text] in the styles of [like].
Run _dressed(Run like, String text) =>
    Run(text, code: like.code, bold: like.bold, italic: like.italic, struck: like.struck);
