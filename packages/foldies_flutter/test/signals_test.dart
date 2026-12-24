import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

void main() {
  test('hears shouting only from five capital letters on', () {
    expect(isShouting('OLÁ!'), isFalse);
    expect(isShouting('PARA AGORA'), isTrue);
    expect(isShouting('Para AGORA'), isFalse);
    expect(isShouting('12345 !!!'), isFalse);
  });

  test('counts a paste as long past 180 characters', () {
    expect(isLongPaste('x' * 180), isFalse);
    expect(isLongPaste('x' * 181), isTrue);
  });

  test('hears thanks with or without accents and case', () {
    for (final thanks in ['Muito OBRIGADA!', 'valeu', 'brigado, viu', 'obrigádo']) {
      expect(isThanks(thanks), isTrue, reason: thanks);
    }
    expect(isThanks('obrigatório'), isFalse);
  });

  test('matches names after an @ at the end, ignoring accents however they are written', () {
    expect(mentionedNames('oi @to', ['Tomé', 'Íris', 'Toni']), ['Tomé', 'Toni']);
    expect(mentionedNames('oi @iri', ['Tomé', 'Íris']), ['Íris']);
    expect(mentionedNames('oi @tome', ['Tome\u0301']), ['Tome\u0301']);
    expect(mentionedNames('oi @', ['Tomé']), isEmpty);
    expect(mentionedNames('@tomé disse', ['Tomé']), isEmpty);
  });

  test('plays shouting once per message and erased-all when four or more letters go', () {
    var memory = emptyComposer;
    List<FoldieReaction> play(String text) {
      final edit = composerEdit(memory, text);
      memory = edit.memory;
      return edit.reactions;
    }

    expect(play('PARA'), isEmpty);
    expect(play('PARAR'), [FoldieReaction.allCaps]);
    expect(play('PARARR'), isEmpty);
    expect(play(''), [FoldieReaction.erasedAll]);
    expect(play('abc'), isEmpty);
    expect(play(''), isEmpty);
    expect(play('AGORA'), [FoldieReaction.allCaps]);
  });

  test('seeks, gets drowsy and sleeps at 2, 15 and 40 minutes, times patience', () {
    BoredomStage after(int minutes, FoldieTemperament t) => boredom(Duration(minutes: minutes), t);
    expect(after(1, FoldieTemperament.curious), BoredomStage.none);
    expect(after(3, FoldieTemperament.curious), BoredomStage.seek);
    expect(after(16, FoldieTemperament.curious), BoredomStage.drowsy);
    expect(after(41, FoldieTemperament.curious), BoredomStage.asleep);
    expect(after(33, FoldieTemperament.calm), BoredomStage.asleep);
    expect(after(41, FoldieTemperament.shy), BoredomStage.drowsy);
    const demo = Duration(seconds: 13);
    expect(boredom(demo, FoldieTemperament.curious, demo: true), BoredomStage.seek);
  });

  test('a label cuts a long name, never inside what a reader sees as one character', () {
    expect(boundedName('👩‍💻' * 50, '?', limit: 5), '${'👩‍💻' * 4}…');
    expect(boundedName(' a \n b ', '?'), 'a b');
    expect(boundedName('   ', '?'), '?');
  });
}
