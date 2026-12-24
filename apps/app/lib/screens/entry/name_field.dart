import 'dart:ui' show SemanticsValidationResult;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';

/// STAND-IN for the shared field of one line. One line to write a name in: `.name-field` of `app.css`.
class NameField extends StatefulWidget {
  const NameField({
    required this.text,
    required this.focus,
    required this.label,
    required this.hint,
    required this.most,
    required this.onSubmit,
    this.isWrong = false,
    this.readOnly = false,
    super.key,
  });
  final TextEditingController text;
  final FocusNode focus;

  /// What a screen reader calls it, and what it says after.
  final String label;
  final String hint;

  /// The most it takes, as a browser counts it.
  final int most;
  final VoidCallback onSubmit;
  final bool isWrong;
  final bool readOnly;

  @override
  State<NameField> createState() => _NameFieldState();
}

class _NameFieldState extends State<NameField> implements TextSelectionGestureDetectorBuilderDelegate {
  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);
  late final _most = _AtMost(widget.most);

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    return Semantics(
      label: widget.label,
      hint: widget.hint,
      validationResult: widget.isWrong ? SemanticsValidationResult.invalid : SemanticsValidationResult.none,
      child: _gestures.buildGestureDetector(
        behavior: HitTestBehavior.translucent,
        child: ListenableBuilder(
          listenable: widget.focus,
          builder: (context, field) => DecoratedBox(
            decoration: BoxDecoration(
              color: talk.background,
              borderRadius: const BorderRadius.all(Radius.circular(12)),
              border: widget.isWrong
                  ? Border.all(color: color.stoppedTalk, width: 2)
                  : widget.focus.hasFocus
                  ? Border.all(color: talk.strong, width: 2)
                  : Border.all(color: color.line),
            ),
            child: field,
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 54),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                heightFactor: 1,
                child: EditableText(
                  key: editableTextKey,
                  controller: widget.text,
                  focusNode: widget.focus,
                  readOnly: widget.readOnly,
                  rendererIgnoresPointer: true,
                  style: TextStyles.body.copyWith(color: widget.readOnly ? talk.support : color.text),
                  cursorColor: color.text,
                  backgroundCursorColor: color.line,
                  selectionColor: color.focus.withValues(alpha: 0.35),
                  keyboardAppearance: context.fold == FoldTheme.light ? Brightness.light : Brightness.dark,
                  textCapitalization: TextCapitalization.sentences,
                  textInputAction: TextInputAction.go,
                  autofillHints: null,
                  inputFormatters: [_most],
                  // The focus stays where it is, as in a browser.
                  onEditingComplete: () {},
                  onSubmitted: (_) => widget.onSubmit(),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Keeps what fits in [most], counted as `maxlength` of a browser counts, and cuts no letter in half.
class _AtMost extends TextInputFormatter {
  _AtMost(this.most);
  final int most;

  @override
  TextEditingValue formatEditUpdate(TextEditingValue before, TextEditingValue after) {
    if (after.text.length <= most) return after;
    final kept = StringBuffer();
    for (final letter in after.text.characters) {
      if (kept.length + letter.length > most) break;
      kept.write(letter);
    }
    return TextEditingValue(
      text: kept.toString(),
      selection: TextSelection.collapsed(offset: after.selection.end.clamp(0, kept.length)),
    );
  }
}
