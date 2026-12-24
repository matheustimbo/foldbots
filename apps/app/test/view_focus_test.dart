import 'dart:ui' show ViewFocusDirection, ViewFocusEvent, ViewFocusState;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/testing.dart';

import 'app_kit.dart';

/// What the browser says when the focus comes into the app, and leaves it.
void main() {
  String? focused() => FocusManager.instance.primaryFocus?.debugLabel;

  testWidgets('what the app gave the focus to keeps it, and Tab from outside begins at the first control', (
    tester,
  ) async {
    await showApp(tester, client: FakeClient(space([bot('Bento')])), size: side);
    void tell(ViewFocusState state) => tester.binding.handleViewFocusChanged(
      ViewFocusEvent(viewId: tester.view.viewId, state: state, direction: ViewFocusDirection.forward),
    );
    final row = find.ancestor(of: find.text('Bento').first, matching: find.byType(Focus)).first;
    tester.widget<Focus>(row).focusNode!.requestFocus();
    await tester.pump();
    final had = FocusManager.instance.primaryFocus;
    tell(ViewFocusState.focused);
    await tester.pump();
    expect(FocusManager.instance.primaryFocus, same(had));
    tell(ViewFocusState.unfocused);
    await tester.pump();
    tell(ViewFocusState.focused);
    await tester.pump();
    expect(focused(), 'the search');
  });
}
