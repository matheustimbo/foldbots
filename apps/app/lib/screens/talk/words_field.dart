import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/selectable.dart';

/// Where the owner writes: one line, or as many as it takes. It has no ground of its own.
///
/// STAND-IN: `LineField` has a ground of its own, one line, and no key that sends and goes on writing.
class WordsField extends StatefulWidget {
  const WordsField({
    required this.text,
    required this.label,
    required this.onChanged,
    required this.focusNode,
    this.placeholder,
    this.hint,
    this.onSubmit,
    this.max,
    this.minLines = 1,
    super.key,
  });

  /// What is in it: it follows, unless it has just that.
  final String text;

  /// What a screen reader calls it, and then says of it.
  final String label;
  final String? hint;
  final String? placeholder;
  final ValueChanged<String> onChanged;
  final FocusNode focusNode;

  /// Enter sends it, and it is one line. Null: Enter begins a line.
  final VoidCallback? onSubmit;

  /// The most of it, in UTF-16 units.
  final int? max;
  final int minLines;

  @override
  State<WordsField> createState() => _WordsFieldState();
}

class _WordsFieldState extends State<WordsField> implements TextSelectionGestureDetectorBuilderDelegate {
  late final _words = TextEditingController(text: widget.text);
  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);

  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  @override
  void didUpdateWidget(WordsField old) {
    super.didUpdateWidget(old);
    if (widget.text == _words.text) return;
    _words.value = TextEditingValue(
      text: widget.text,
      selection: TextSelection.collapsed(offset: widget.text.length),
    );
  }

  static bool get _isPhone =>
      defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;
  bool _handles = false;

  void _selected(TextSelection selection, SelectionChangedCause? cause) {
    final handles = cause == SelectionChangedCause.longPress || cause == SelectionChangedCause.drag && _handles;
    if (handles != _handles) setState(() => _handles = handles);
  }

  void _enter() {
    // On a computer, an input method's own Enter chooses a word. A phone's keyboard keeps the last word open all the time.
    if (!_isPhone && _words.value.isComposingRangeValid) return;
    widget.onSubmit!();
  }

  @override
  void dispose() {
    _words.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color.text;
    final focus = context.fold.color.focus;
    final style = TextStyles.body.copyWith(color: color);
    final isLine = widget.onSubmit != null;
    final placeholder = widget.placeholder;
    final field = EditableText(
      key: editableTextKey,
      controller: _words,
      focusNode: widget.focusNode,
      style: style,
      cursorColor: color,
      backgroundCursorColor: focus,
      selectionColor: focus.withValues(alpha: 0.35),
      minLines: isLine ? null : widget.minLines,
      maxLines: isLine ? 1 : null,
      keyboardType: isLine ? TextInputType.text : TextInputType.multiline,
      textInputAction: isLine ? TextInputAction.send : TextInputAction.newline,
      textCapitalization: TextCapitalization.sentences,
      rendererIgnoresPointer: true,
      inputFormatters: [if (widget.max case final max?) _AtMost(max)],
      onChanged: widget.onChanged,
      // It goes, and the owner goes on writing.
      onEditingComplete: isLine ? _enter : null,
      contextMenuBuilder: fieldMenu,
      selectionControls: _isPhone ? SelectionHandles(focus) : emptyTextSelectionControls,
      showSelectionHandles: _isPhone && _handles,
      onSelectionChanged: _selected,
    );
    return MergeSemantics(
      child: Semantics(
        label: widget.label,
        hint: widget.hint,
        child: TextFieldTapRegion(
          child: _gestures.buildGestureDetector(
            behavior: HitTestBehavior.translucent,
            child: Stack(
              children: [
                if (placeholder != null)
                  Positioned.fill(
                    child: ValueListenableBuilder(
                      valueListenable: _words,
                      builder: (context, words, _) => words.text.isEmpty
                          ? ExcludeSemantics(
                              child: Text(
                                placeholder,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: style.copyWith(color: context.talk.support),
                              ),
                            )
                          : const SizedBox.shrink(),
                    ),
                  ),
                field,
              ],
            ),
          ),
        ),
      ),
    );
  }

  @override
  void debugFillProperties(DiagnosticPropertiesBuilder properties) {
    super.debugFillProperties(properties);
    properties.add(StringProperty('label', widget.label));
  }
}

/// What does not fit is not taken, and no letter is cut in two.
class _AtMost extends TextInputFormatter {
  _AtMost(this.max);
  final int max;

  @override
  TextEditingValue formatEditUpdate(TextEditingValue oldValue, TextEditingValue newValue) {
    if (newValue.text.length <= max) return newValue;
    if (oldValue.text.length == max) return oldValue;
    var text = newValue.text.substring(0, max);
    final last = text.codeUnitAt(max - 1);
    if (last >= 0xD800 && last < 0xDC00) text = text.substring(0, max - 1);
    return TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: newValue.selection.end.clamp(0, text.length)),
    );
  }
}
