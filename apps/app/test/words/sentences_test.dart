import 'package:app/words/sentences.dart';
import 'package:app/words/words.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

void main() {
  test('says why something the owner asked for did not happen', () {
    expect(
      {
        for (final reason in [
          const Rejected(CommandRejectionKnown.busy),
          const Rejected(CommandRejectionUnknown('later')),
          ...Unheard.values,
        ])
          '$reason': whyNot(reason),
      }.values,
      [
        t.refusal(CommandRejectionKnown.busy),
        t.unknownRefusal,
        t.refusalUndecodable,
        t.refusalUnknownReply,
        t.devices.noAnswer,
        t.devices.noAnswer,
      ],
    );
  });
}
