import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/glass.dart';
import '../../ui/icon.dart';
import '../../ui/keyboard.dart';
import '../../ui/press.dart';
import '../../ui/selectable.dart';
import '../../words/words.dart';

/// The field of the search, of glass at the foot of the list. It says that it has the focus with its edge.
class SearchField extends StatefulWidget {
  const SearchField({required this.label, required this.hint, required this.query, required this.focusNode, super.key});

  /// What a screen reader says of it.
  final String label;

  /// In it while it is empty.
  final String hint;
  final ValueNotifier<String> query;
  final FocusNode focusNode;

  @override
  State<SearchField> createState() => _SearchFieldState();
}

class _SearchFieldState extends State<SearchField> implements TextSelectionGestureDetectorBuilderDelegate {
  late final _text = TextEditingController(text: widget.query.value)..addListener(_wrote);
  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);

  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  @override
  void initState() {
    super.initState();
    widget.query.addListener(_sync);
  }

  @override
  void didUpdateWidget(SearchField old) {
    super.didUpdateWidget(old);
    if (old.query != widget.query) {
      old.query.removeListener(_sync);
      widget.query.addListener(_sync);
      _sync();
    }
  }

  void _wrote() {
    if (widget.query.value != _text.text) widget.query.value = _text.text;
  }

  void _sync() {
    if (_text.text != widget.query.value) {
      _text.value = TextEditingValue(
        text: widget.query.value,
        selection: TextSelection.collapsed(offset: widget.query.value.length),
      );
    }
  }

  void _clear() {
    _text.clear();
    widget.focusNode.requestFocus();
  }

  @override
  void dispose() {
    widget.query.removeListener(_sync);
    _text.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Semantics(
      enabled: true,
      label: widget.label,
      child: ListenableBuilder(
        listenable: Listenable.merge([_text, widget.focusNode]),
        child: _gestures.buildGestureDetector(
          behavior: HitTestBehavior.translucent,
          child: EditableText(
            key: editableTextKey,
            controller: _text,
            focusNode: widget.focusNode,
            style: TextStyles.field.copyWith(color: color.text),
            cursorColor: color.brand,
            backgroundCursorColor: color.hint,
            selectionColor: color.brand.withValues(alpha: 0.35),
            rendererIgnoresPointer: true,
            contextMenuBuilder: fieldMenu,
            autocorrect: false,
            textInputAction: TextInputAction.search,
          ),
        ),
        builder: (context, field) => SearchGround(
          isOn: widget.focusNode.hasFocus,
          end: _text.text.isEmpty
              ? null
              : Press(
                  onPress: _clear,
                  label: t.home.closeSearch,
                  radius: const BorderRadius.all(Radius.circular(Sizes.touch / 2)),
                  child: SizedBox(
                    width: Sizes.touch,
                    height: Sizes.touch,
                    child: Center(child: PicIcon(Pic.close, size: 17, stroke: 1.9, color: color.hint)),
                  ),
                ),
          child: Stack(
            alignment: AlignmentDirectional.centerStart,
            children: [
              if (_text.text.isEmpty) ExcludeSemantics(child: SearchHint(widget.hint)),
              field!,
            ],
          ),
        ),
      ),
    );
  }
}

/// The glass of the search. Every part of it leads to the field.
class SearchGround extends StatelessWidget {
  const SearchGround({required this.isOn, required this.child, this.end, super.key});
  final bool isOn;
  final Widget child;
  final Widget? end;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return FieldGround(
      child: Glass(
        radius: const BorderRadius.all(Radius.circular(Sizes.fieldRadius)),
        strength: Glass.field,
        edge: isOn ? color.brand : null,
        halo: isOn ? color.brand.withValues(alpha: 0.08) : null,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 46),
          child: Padding(
            padding: EdgeInsets.fromLTRB(13, 0, end == null ? 13 : 2, 0),
            child: Row(
              spacing: 8,
              children: [
                PicIcon(Pic.search, size: 19, stroke: 1.75, color: color.hint),
                Expanded(
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: Sizes.touch),
                    child: Align(alignment: AlignmentDirectional.centerStart, heightFactor: 1, child: child),
                  ),
                ),
                ?end,
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class SearchHint extends StatelessWidget {
  const SearchHint(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text,
    maxLines: 1,
    overflow: TextOverflow.ellipsis,
    style: TextStyles.field.copyWith(color: context.fold.color.hint),
  );
}
