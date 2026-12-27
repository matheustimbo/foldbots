import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/keyboard.dart';
import '../../ui/selectable.dart';

/// The field of the search, in the bar over the list. It says that it has the focus with a line under it.
class SearchField extends StatefulWidget {
  const SearchField({required this.label, required this.onChanged, super.key});
  final String label;
  final ValueChanged<String> onChanged;

  @override
  State<SearchField> createState() => _SearchFieldState();
}

class _SearchFieldState extends State<SearchField> implements TextSelectionGestureDetectorBuilderDelegate {
  final _text = TextEditingController();
  final _focus = FocusNode(debugLabel: 'the text of the search');
  late final _gestures = TextSelectionGestureDetectorBuilder(delegate: this);

  @override
  final editableTextKey = GlobalKey<EditableTextState>();
  @override
  bool get forcePressEnabled => false;
  @override
  bool get selectionEnabled => true;

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Semantics(
      enabled: true,
      label: widget.label,
      child: ListenableBuilder(
        listenable: Listenable.merge([_text, _focus]),
        child: _gestures.buildGestureDetector(
          behavior: HitTestBehavior.translucent,
          child: EditableText(
            key: editableTextKey,
            controller: _text,
            focusNode: _focus,
            autofocus: true,
            style: TextStyles.body.copyWith(color: color.topText),
            cursorColor: color.topText,
            backgroundCursorColor: color.place,
            selectionColor: color.place.withValues(alpha: 0.35),
            rendererIgnoresPointer: true,
            contextMenuBuilder: fieldMenu,
            autocorrect: false,
            textInputAction: TextInputAction.search,
            onChanged: widget.onChanged,
          ),
        ),
        builder: (context, field) => FieldGround(
          child: Container(
            constraints: const BoxConstraints(minHeight: Sizes.touch),
            alignment: AlignmentDirectional.centerStart,
            foregroundDecoration: BoxDecoration(
              border: Border(
                bottom: BorderSide(color: _focus.hasFocus ? color.topText : const Color(0x00000000), width: 2),
              ),
            ),
            child: Stack(
              children: [
                if (_text.text.isEmpty)
                  ExcludeSemantics(
                    child: Text(
                      widget.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyles.body.copyWith(color: color.place),
                    ),
                  ),
                field!,
              ],
            ),
          ),
        ),
      ),
    );
  }
}
