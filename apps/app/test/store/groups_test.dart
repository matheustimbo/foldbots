import 'package:app/store/channels.dart';
import 'package:app/store/groups.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../kit.dart';

/// Which conversation is in which group is the client's to say, and its own tests hold that.
void main() {
  test('gives the same object while no row comes, goes or moves', () {
    final state = space([bot('Bento'), bot('Pipa')]);
    final rows = groupsOf(state);
    expect(groupsOf(state.copyWith(status: ConnectionStatus.offline)), same(rows));
    expect(groupsOf(hears(state, talkWith('Bento'), said('oi'))), same(rows));
    expect(groupsOf(doing(state, 'Bento', BotActivityKnown.working)), isNot(rows));
  });

  test('names one or two, and from three the first and how many more', () {
    const lists = [
      ['Convites'],
      ['Convites', 'Site'],
      ['Convites', 'Site', 'Fotos'],
      ['A', 'B', 'C', 'D'],
    ];
    expect(
      [for (final names in lists) namesOf(names)],
      ['Convites', 'Convites e Site', 'Convites e mais 2', 'A e mais 3'],
    );
  });
}
