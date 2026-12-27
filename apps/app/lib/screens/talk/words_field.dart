import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/selectable.dart';

/// Where the owner writes, in as many lines as it takes. It has no ground of its own.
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
    this.style = TextStyles.body,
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

  /// Enter sends it, and begins a line only with Shift. Null: Enter begins a line.
  final VoidCallback? onSubmit;

  /// The most of it, in UTF-16 units.
  final int? max;
  final int minLines;
  final TextStyle style;

  @override
  State<WordsField> createState() => WordsFieldState();
}

class WordsFieldState extends State<WordsField> implements TextSelectionGestureDetectorBuilderDelegate {
  late final _words = TextEditingController(text: widget.text);
  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);

  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  @override
  void didUpdateWidget(WordsField oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.text == _words.text) return;
    _words.value = TextEditingValue(
      text: widget.text,
      selection: TextSelection.collapsed(offset: widget.text.length),
    );
  }

  /// What the owner typed while the focus was elsewhere goes where the caret was left.
  void type(String character) {
    final (:text, :selection) = (text: _words.text, selection: _words.selection);
    final at = selection.isValid ? selection : TextSelection.collapsed(offset: text.length);
    _words.value = TextEditingValue(
      text: text.replaceRange(at.start, at.end, character),
      selection: TextSelection.collapsed(offset: at.start + character.length),
    );
    widget.onChanged(_words.text);
  }

  static bool get _isPhone =>
      defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;
  bool _handles = false;

  void _selected(TextSelection selection, SelectionChangedCause? cause) {
    final handles = cause == SelectionChangedCause.longPress || cause == SelectionChangedCause.drag && _handles;
    if (handles != _handles) setState(() => _handles = handles);
  }

  /// The send key of a phone's keyboard comes as an action of the field, and Enter of any other as a key. In a browser
  /// the field stays multiline so pasted line breaks are kept, while its action still labels the phone's key as send.
  static bool get _hasSendKey => _isPhone && !kIsWeb;

  /// On mobile web, `TextInputAction.send` sets `enterkeyhint="send"` while `_key` handles Enter; keeping an empty
  /// completion handler stops `EditableText` from dropping focus without sending twice.
  static void _keepFocus() {}

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    final isEnter = event.logicalKey == LogicalKeyboardKey.enter || event.logicalKey == LogicalKeyboardKey.numpadEnter;
    if (!isEnter || widget.onSubmit == null || event is KeyUpEvent) return KeyEventResult.ignored;
    // On a computer, an input method's own Enter chooses a word. A phone's keyboard keeps the last word open all the time.
    if (!_isPhone && _words.value.isComposingRangeValid) return KeyEventResult.ignored;
    if (HardwareKeyboard.instance.isShiftPressed) {
      type('\n');
    } else if (event is KeyDownEvent) {
      widget.onSubmit!();
    }
    return KeyEventResult.handled;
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
    final style = widget.style.copyWith(color: color);
    final sends = widget.onSubmit != null && _hasSendKey;
    final placeholder = widget.placeholder;
    final field = EditableText(
      key: editableTextKey,
      controller: _words,
      focusNode: widget.focusNode,
      // A button may give it the focus, and the next key would take the place of the whole draft.
      selectAllOnFocus: false,
      style: style,
      cursorColor: color,
      backgroundCursorColor: focus,
      selectionColor: focus.withValues(alpha: 0.35),
      minLines: widget.minLines,
      maxLines: null,
      keyboardType: sends ? TextInputType.text : TextInputType.multiline,
      textInputAction: widget.onSubmit != null && _isPhone ? TextInputAction.send : TextInputAction.newline,
      textCapitalization: TextCapitalization.sentences,
      rendererIgnoresPointer: true,
      inputFormatters: [if (widget.max case final max?) _AtMost(max)],
      onChanged: widget.onChanged,
      // It goes, and the owner goes on writing.
      onEditingComplete: sends
          ? widget.onSubmit
          : widget.onSubmit != null && _isPhone
          ? _keepFocus
          : null,
      contextMenuBuilder: fieldMenu,
      selectionControls: _isPhone ? SelectionHandles(focus) : emptyTextSelectionControls,
      showSelectionHandles: _isPhone && _handles,
      onSelectionChanged: _selected,
    );
    return MergeSemantics(
      child: Semantics(
        enabled: true,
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
                                maxLines: widget.minLines,
                                overflow: TextOverflow.ellipsis,
                                style: style.copyWith(color: context.talk.support),
                              ),
                            )
                          : const SizedBox.shrink(),
                    ),
                  ),
                Focus(canRequestFocus: false, skipTraversal: true, onKeyEvent: _key, child: field),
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

/// What does not fit is not taken: it is cut from what comes in, and never from what was there. No letter is cut in two.
class _AtMost extends TextInputFormatter {
  _AtMost(this.most);
  final int most;

  @override
  TextEditingValue formatEditUpdate(TextEditingValue oldValue, TextEditingValue newValue) {
    final (was, now) = (oldValue.text, newValue.text);
    if (now.length <= most || now.length <= was.length) return newValue;
    // What is the same before and after what came in.
    final least = min(was.length, now.length);
    var before = 0;
    while (before < least && was.codeUnitAt(before) == now.codeUnitAt(before)) {
      before++;
    }
    if (before > 0 && _opensPair(now.codeUnitAt(before - 1))) before--;
    var after = 0;
    while (after < least - before && was.codeUnitAt(was.length - 1 - after) == now.codeUnitAt(now.length - 1 - after)) {
      after++;
    }
    if (after > 0 && _closesPair(now.codeUnitAt(now.length - after))) after--;
    var end = before + max<int>(0, most - before - after);
    if (end > before && _opensPair(now.codeUnitAt(end - 1))) end--;
    if (end == before && before + after == was.length) return oldValue;
    return TextEditingValue(
      text: now.replaceRange(end, now.length - after, ''),
      selection: TextSelection.collapsed(offset: end),
    );
  }

  static bool _opensPair(int unit) => unit >= 0xD800 && unit < 0xDC00;
  static bool _closesPair(int unit) => unit >= 0xDC00 && unit < 0xE000;
}
