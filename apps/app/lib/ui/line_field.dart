import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart' show codePoints;

import '../theme/theme.dart';
import '../words/words.dart';
import 'card.dart';
import 'keyboard.dart';
import 'selectable.dart';

/// One line of the owner's, with how much of it there is room for. The space above it is the page's.
///
/// What it shows is [value]: the page keeps what [onChanged] gives and hands it back.
class LineField extends StatefulWidget {
  const LineField({
    required this.value,
    required this.onChanged,
    required this.onEnter,
    this.label,
    this.aloud,
    this.placeholder,
    this.prefix,
    this.max,
    this.near,
    this.wrong,
    this.wrongLive = true,
    this.hint,
    this.described,
    this.fixed = false,
    this.focusNode,
    this.autofocus = false,
    this.color,
    this.height = 54,
    this.action,
    this.capitals,
    this.corrects = true,
    super.key,
  }) : assert(label != null || aloud != null, 'A field has a name');

  final String value;
  final ValueChanged<String> onChanged;
  final VoidCallback onEnter;

  /// Over the field.
  final String? label;

  /// The name of a field with no [label] over it, for a screen reader.
  final String? aloud;
  final String? placeholder;

  /// What stands before what is written, and is no part of it. A name after it starts small, and is the last field.
  final String? prefix;

  /// How many letters fit. A full field takes no more, and of a text that is pasted it takes what fits.
  final int? max;

  /// From this many letters on, how many there are is said.
  final int? near;

  /// What is wrong with it, under it.
  final String? wrong;

  /// What is wrong just happened, and a screen reader says it.
  final bool wrongLive;

  /// Under a field with no [label].
  final String? hint;

  /// What the page wrote of it elsewhere, such as over it. A screen reader says it with the field, in the place of [hint],
  /// until something is [wrong].
  final String? described;

  /// It can be read and not written.
  final bool fixed;
  final FocusNode? focusNode;
  final bool autofocus;

  /// Its ground. Null: a sheet's. In a card it is the page's.
  final Color? color;
  final double height;

  /// The key of a phone's keyboard. Null: the next field, or done after a [prefix].
  final TextInputAction? action;

  /// Whether a sentence starts with a capital. Null: yes, except after a [prefix].
  final bool? capitals;

  /// The device corrects the words and suggests others. Not for a path, or what else is no word.
  final bool corrects;

  @override
  State<LineField> createState() => _LineFieldState();
}

class _LineFieldState extends State<LineField> implements TextSelectionGestureDetectorBuilderDelegate {
  static const _radius = BorderRadius.all(Radius.circular(12));

  late final _text = TextEditingController(text: widget.value);
  FocusNode? _own;
  FocusNode get _node => widget.focusNode ?? (_own ??= FocusNode(debugLabel: widget.label ?? widget.aloud));
  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);
  bool _handles = false;

  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  @override
  void didUpdateWidget(LineField old) {
    super.didUpdateWidget(old);
    if (widget.value == _text.text) return;
    _text.value = TextEditingValue(
      text: widget.value,
      selection: TextSelection.collapsed(offset: widget.value.length),
    );
  }

  @override
  void dispose() {
    _text.dispose();
    _own?.dispose();
    super.dispose();
  }

  void _enter(String _) {
    // On a computer, an input method's own Enter chooses a word. A phone's keyboard keeps the last word open all the time.
    final phone = defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;
    if (!phone && _text.value.isComposingRangeValid) return;
    widget.onEnter();
  }

  void _write() {
    _node.requestFocus();
    editableTextKey.currentState?.requestKeyboard();
  }

  void _selected(TextSelection selection, SelectionChangedCause? cause) {
    final handles = cause == SelectionChangedCause.longPress || cause == SelectionChangedCause.drag && _handles;
    if (handles != _handles) setState(() => _handles = handles);
    if (cause == SelectionChangedCause.longPress) editableTextKey.currentState?.bringIntoView(selection.base);
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final prefix = widget.prefix;
    final max = widget.max;
    final written = codePoints(widget.value);
    final counted = switch ((max, widget.near)) {
      (final max?, final near?) when written >= near => t.newBot.counted(written, max),
      _ => '',
    };
    final count = Text(counted, style: TextStyles.situation.copyWith(color: talk.support));
    final placeholder = widget.placeholder;
    final phone = defaultTargetPlatform == TargetPlatform.android || defaultTargetPlatform == TargetPlatform.iOS;

    final input = EditableText(
      key: editableTextKey,
      controller: _text,
      focusNode: _node,
      autofocus: widget.autofocus,
      readOnly: widget.fixed,
      style: TextStyles.body.copyWith(color: color.text),
      cursorColor: color.text,
      backgroundCursorColor: color.hint,
      selectionColor: color.focus.withValues(alpha: 0.35),
      selectionControls: phone ? SelectionHandles(color.focus) : emptyTextSelectionControls,
      showSelectionHandles: phone && _handles,
      rendererIgnoresPointer: true,
      contextMenuBuilder: fieldMenu,
      autocorrect: widget.corrects,
      enableSuggestions: widget.corrects,
      smartDashesType: widget.corrects ? null : SmartDashesType.disabled,
      smartQuotesType: widget.corrects ? null : SmartQuotesType.disabled,
      textCapitalization: widget.capitals ?? prefix == null ? TextCapitalization.sentences : TextCapitalization.none,
      textInputAction: widget.action ?? (prefix == null ? TextInputAction.next : TextInputAction.done),
      inputFormatters: [if (max != null) _AtMost(max)],
      onChanged: widget.onChanged,
      onSelectionChanged: _selected,
      // The page says where the focus goes.
      onEditingComplete: () {},
      onSubmitted: _enter,
    );

    final field = Semantics(
      container: true,
      enabled: true,
      label: [?widget.label ?? widget.aloud, if (widget.label != null && counted != '') counted].join(' '),
      hint: widget.wrong ?? widget.described ?? widget.hint ?? placeholder,
      validationResult: widget.wrong == null ? SemanticsValidationResult.none : SemanticsValidationResult.invalid,
      onTap: _write,
      child: Stack(
        alignment: AlignmentDirectional.centerStart,
        children: [
          if (placeholder != null)
            ExcludeSemantics(
              child: ValueListenableBuilder(
                valueListenable: _text,
                builder: (context, value, child) => Visibility.maintain(visible: value.text.isEmpty, child: child!),
                child: Text(
                  placeholder,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyles.body.copyWith(color: talk.support),
                ),
              ),
            ),
          input,
        ],
      ),
    );

    final box = ListenableBuilder(
      listenable: _node,
      builder: (context, child) => DecoratedBox(
        decoration: BoxDecoration(
          color: widget.color ?? color.sheet,
          borderRadius: _radius,
          border: widget.wrong != null
              ? Border.all(color: color.stoppedTalk, width: 2)
              : _node.hasFocus
              ? Border.all(color: talk.strong, width: 2)
              : Border.all(color: color.line),
        ),
        child: child,
      ),
      child: _gestures.buildGestureDetector(
        behavior: HitTestBehavior.opaque,
        child: MouseRegion(
          cursor: SystemMouseCursors.text,
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: widget.height),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Row(
                children: [
                  if (prefix != null)
                    Padding(
                      padding: const EdgeInsets.only(right: 3),
                      child: ExcludeSemantics(
                        child: Text(prefix, style: TextStyles.strong.copyWith(color: talk.support)),
                      ),
                    ),
                  Expanded(child: field),
                ],
              ),
            ),
          ),
        ),
      ),
    );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (widget.label case final label?)
          // The field says it.
          ExcludeSemantics(
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: _write,
              child: Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.baseline,
                  textBaseline: TextBaseline.alphabetic,
                  spacing: 12,
                  children: [
                    Expanded(
                      child: Text(label, style: TextStyles.hintStrong.copyWith(color: color.text)),
                    ),
                    count,
                  ],
                ),
              ),
            ),
          ),
        FieldGround(child: box),
        if (widget.wrong case final wrong?)
          Padding(
            padding: const EdgeInsets.only(top: 7),
            child: Trouble(wrong, live: widget.wrongLive),
          ),
        if (widget.label == null && (widget.hint != null || widget.near != null))
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 20),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 12,
                children: [
                  Expanded(
                    child: Text(widget.hint ?? '', style: TextStyles.situation.copyWith(color: talk.support)),
                  ),
                  count,
                ],
              ),
            ),
          ),
      ],
    );
  }
}

/// Takes of what is written only what there is room for, and keeps all that was there. Letters are counted as the service
/// counts them.
class _AtMost extends TextInputFormatter {
  const _AtMost(this.max);
  final int max;

  @override
  TextEditingValue formatEditUpdate(TextEditingValue old, TextEditingValue now) {
    final over = codePoints(now.text) - max;
    if (over <= 0) return now;
    // What was written ends at the cursor, and starts where the two texts part.
    final end = now.selection.isValid ? now.selection.end : now.text.length;
    final after = now.text.substring(end);
    final before = old.text.endsWith(after) ? old.text.substring(0, old.text.length - after.length) : '';
    var start = 0;
    while (start < end && start < before.length && now.text.codeUnitAt(start) == before.codeUnitAt(start)) {
      start++;
    }
    // Not in the middle of a letter of two units.
    if (start > 0 && now.text.codeUnitAt(start - 1) & 0xFC00 == 0xD800) start--;
    final written = now.text.substring(start, end).runes;
    final kept = String.fromCharCodes(written.take(math.max(0, written.length - over)));
    return TextEditingValue(
      text: now.text.substring(0, start) + kept + after,
      selection: TextSelection.collapsed(offset: start + kept.length),
    );
  }
}
