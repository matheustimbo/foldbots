// What a service offers, by the contract's own cases.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/offers.dart';
import 'package:test/test.dart';

import 'support/sequences.dart';

void main() {
  final cases = (contractCases()['offers']! as List<Object?>).cast<Json>();
  for (final offer in cases) {
    test(offer['about'], () {
      final abilities = (offer['abilities'] as List<Object?>? ?? const [])
          .map(Ability.fromJson)
          .whereType<AbilityKnown>();
      final state = const ClientState().copyWith(
        serviceVersion: (offer['version']! as int,),
        abilities: {...abilities},
      );
      expect(
        takes(state, Command.fromJson(offer['command'])),
        offer['offered'],
      );
    });
  }
}
