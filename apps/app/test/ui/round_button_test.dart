import 'package:app/ui/icon.dart';
import 'package:app/ui/round_button.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  testWidgets('is as large as a finger, says its name, and is pressed', (tester) async {
    final handle = tester.ensureSemantics();
    var pressed = 0;
    await showWidget(tester, RoundButton(Pic.plus, label: 'Criar', onPress: () => pressed++));
    expect(tester.getSize(find.byType(RoundButton)), const Size(44, 44));
    expect(tester.getSemantics(find.bySemanticsLabel('Criar')), isSemantics(isButton: true, hasTapAction: true));
    // To its very edge.
    await tester.tapAt(tester.getTopLeft(find.byType(RoundButton)) + const Offset(22, 1));
    expect(pressed, 1);
    handle.dispose();
  });
}
