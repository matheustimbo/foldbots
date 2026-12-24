import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The two files of words, side by side: same places, same sentences, letter for letter. What this
/// app does with a sentence that moved in one of them only is up to a person, so nothing is generated.
void main() {
  final react = _react(File('../web/src/i18n/pt-BR.ts').readAsStringSync());
  final here = _dart(File('lib/words/pt_br.dart').readAsStringSync());

  test('the reader finds the words of both files', () {
    expect(react['app.reload'], ['Recarregar']);
    expect(here['app.reload'], ['Recarregar']);
    expect(react['folders.wrong'], contains('#missing'));
    expect(react.values.expand((words) => words).where((word) => !word.startsWith('#')).length, greaterThan(700));
  });

  test('every place of the React app is here, and no other', () {
    expect(here.keys.toSet().difference(react.keys.toSet()), isEmpty, reason: 'only here');
    expect(react.keys.toSet().difference(here.keys.toSet()), isEmpty, reason: 'only in the React app');
  });

  test('every sentence is the same, word for word', () {
    for (final MapEntry(key: place, value: words) in react.entries) {
      expect(here[place], words, reason: place);
    }
  });
}

/// The members that sit beside the enum in the React record, and have a getter of their own here.
const _apart = {
  'entry.refused.notKept': 'entry.refusedNotKept',
  'entry.refused.linkCut': 'entry.refusedLinkCut',
  'refusal.undecodable': 'refusalUndecodable',
  'refusal.unknownReply': 'refusalUnknownReply',
};

/// Text, a word of code, or a sign.
typedef _Token = ({String kind, String text, List<String> inside});

extension on _Token {
  bool isSign(Set<String> signs) => kind == 'sign' && signs.contains(text);
}

List<_Token> _tokens(String source, {required bool dart}) {
  final tokens = <_Token>[];
  var at = 0;
  final quotes = dart ? "'" : '"`';
  while (at < source.length) {
    final c = source[at];
    if (source.startsWith('//', at)) {
      final end = source.indexOf('\n', at);
      at = end < 0 ? source.length : end;
    } else if (source.startsWith('/*', at)) {
      at = source.indexOf('*/', at) + 2;
    } else if (quotes.contains(c)) {
      final text = StringBuffer();
      final inside = <String>[];
      at++;
      while (source[at] != c) {
        if (source[at] == r'\') {
          // A quote needs its backslash in one language only.
          if (!'\'"`\$'.contains(source[at + 1])) text.write(r'\');
          text.write(source[at + 1]);
          at += 2;
        } else if (source.startsWith(r'${', at) && c != '"') {
          final start = at += 2;
          for (var depth = 0; depth > 0 || source[at] != '}'; at++) {
            if (source[at] == '{') depth++;
            if (source[at] == '}') depth--;
          }
          inside.addAll(_literals(_tokens(source.substring(start, at), dart: dart)));
          text.write('{}');
          at++;
        } else if (dart && source[at] == r'$') {
          at = RegExp(r'\$\w+').matchAsPrefix(source, at)!.end;
          text.write('{}');
        } else {
          text.write(source[at++]);
        }
      }
      at++;
      tokens.add((kind: 'text', text: '$text', inside: inside));
    } else if (RegExp(r'\w+').matchAsPrefix(source, at) case final word?) {
      tokens.add((kind: 'word', text: word[0]!, inside: const []));
      at = word.end;
    } else if (source.startsWith('=>', at)) {
      tokens.add((kind: 'sign', text: '=>', inside: const []));
      at += 2;
    } else {
      if (c.trim().isNotEmpty) tokens.add((kind: 'sign', text: c, inside: const []));
      at++;
    }
  }
  return tokens;
}

/// The sentences of an expression in order, each after the `#key` it answers to, if it has one.
List<String> _literals(List<_Token> tokens) {
  final found = <String>[];
  for (final (i, token) in tokens.indexed) {
    final next = i + 1 < tokens.length ? tokens[i + 1].text : '';
    final after = i + 2 < tokens.length ? tokens[i + 2].text : '';
    final before = i > 0 ? tokens[i - 1].text : '{';
    if (token.kind == 'text') {
      if (token.text.isNotEmpty) found.add(token.text);
      found.addAll(token.inside);
    } else if (token.text == 'NONE_IN' || token.text == '_noneIn') {
      found.add('#none in');
    } else if (token.kind == 'word' && after != 'null' && after != 'unknownHeading') {
      final label = next == ':' && const {'{', '(', ','}.contains(before);
      final choice = next == '=>' && before == '.';
      if (label || choice) found.add('#${token.text}');
    }
  }
  return found;
}

Map<String, List<String>> _react(String source) {
  final all = _tokens(source.substring(source.indexOf('export const ptBR')), dart: false);
  final places = <String, List<String>>{};
  var at = all.indexWhere((token) => token.text == '{');

  List<_Token> until(Set<String> ends, {bool type = false}) {
    final start = at;
    for (var depth = 0; depth > 0 || !all[at].isSign(ends); at++) {
      if (all[at].isSign({'(', '[', '{', if (type) '<'})) depth++;
      if (all[at].isSign({')', ']', '}', if (type) '>'})) depth--;
    }
    return all.sublist(start, at);
  }

  void object(String prefix) {
    at++;
    while (all[at].text != '}') {
      final place = '$prefix${all[at].text}';
      at += 2;
      if (all[at].text == '{') {
        object('$place.');
      } else {
        final value = until(const {',', '}'});
        final arrow = value.first.text == '(' ? value.indexWhere((token) => token.text == '=>') : -1;
        final said = _literals(value.sublist(arrow + 1));
        // `null` is an answer too: the place exists and says nothing.
        places[place] = said;
      }
      if (all[at].text == 'satisfies') until(const {',', '}'}, type: true);
      if (all[at].text == ',') at++;
    }
    at++;
  }

  object('');
  return _asHere(places);
}

/// The records keyed by an enum of the contract, as one place each: here they are one method.
Map<String, List<String>> _asHere(Map<String, List<String>> places) {
  final methods = _dart(File('lib/words/pt_br.dart').readAsStringSync()).keys.toSet();
  final out = <String, List<String>>{};
  for (final MapEntry(key: place, value: words) in places.entries) {
    var under = place;
    final keys = <String>[];
    while (true) {
      final to = _apart[under] ?? under;
      if (methods.contains(to) || !under.contains('.')) {
        under = to;
        break;
      }
      final dot = under.lastIndexOf('.');
      keys.insert(0, '#${under.substring(dot + 1)}');
      under = under.substring(0, dot);
    }
    if (keys.isNotEmpty && !methods.contains(under)) {
      out[place] = words;
      continue;
    }
    final said = out.putIfAbsent(under, () => []);
    if (words.isEmpty) continue;
    if (keys.length == 2 && !said.contains(keys.first)) said.add(keys.first);
    if (keys.isNotEmpty) said.add(keys.last);
    said.addAll(words);
  }
  return out;
}

Map<String, List<String>> _dart(String source) {
  final classes = <String, List<_Token>>{};
  for (final part in source.split(RegExp(r'^class ', multiLine: true)).skip(1)) {
    final body = _tokens(part, dart: true);
    classes[body.first.text] = body;
  }
  final places = <String, List<String>>{};
  void walk(String name, String prefix) {
    final tokens = classes[name]!;
    // `class X { const X();` comes first.
    var at = tokens.indexWhere((token) => token.text == ';') + 1;
    while (tokens[at].text != '}') {
      final start = at;
      for (var depth = 0; depth > 0 || tokens[at].text != ';'; at++) {
        if (tokens[at].isSign(const {'(', '[', '{'})) depth++;
        if (tokens[at].isSign(const {')', ']', '}'})) depth--;
      }
      final member = tokens.sublist(start, at++);
      final arrow = member.indexWhere((token) => token.text == '=>');
      final get = member.indexWhere((token) => token.text == 'get');
      final named = get >= 0 && get < arrow
          ? member[get + 1].text
          : member[member.lastIndexWhere((token) => token.text == '(', arrow) - 1].text;
      final value = member.sublist(arrow + 1);
      if (value.first.text == 'const' && classes.containsKey(value[1].text)) {
        walk(value[1].text, '$prefix$named.');
      } else {
        places['$prefix$named'] = _literals(value);
      }
    }
  }

  walk('Words', '');
  return places;
}
