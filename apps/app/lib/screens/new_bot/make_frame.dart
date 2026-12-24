import 'package:flutter/widgets.dart';

import '../../shell/layout.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/notice.dart';
import '../../ui/page_frame.dart';

/// The room that the bot has over the fields, or beside them.
typedef Stage = ({double width, double height, double face});

/// A page about one bot: the bot over its fields, or beside them from 800 of width on.
///
/// STAND-IN for `ui/page_frame.dart`, which has neither the two columns, nor a part that stays at the top while the rest
/// scrolls, nor a scroll area that takes the focus. Its header and foot are to be that frame's once it does.
class MakeFrame extends StatefulWidget {
  const MakeFrame({
    required this.title,
    required this.back,
    required this.onBack,
    required this.bot,
    required this.fields,
    this.stage = usual,
    this.stays = false,
    this.first,
    this.under,
    this.aside,
    this.foot,
    this.scroll,
    this.ground,
    this.focused = true,
    super.key,
  });

  static const Stage usual = (width: 112, height: 112, face: 104);

  final String title;
  final String back;
  final VoidCallback onBack;
  final Widget Function(BuildContext context, Stage stage, {required bool two}) bot;

  /// `two`: they are beside the bot, and there is room for more in a line.
  final Widget Function(BuildContext context, {required bool two}) fields;

  /// In one column.
  final Stage stage;

  /// In one column the bot is always in sight, as its face is chosen.
  final bool stays;

  /// Over both columns: what stopped the owner.
  final List<Widget>? first;
  final String? under;

  /// At the end of the header.
  final Widget? aside;
  final Widget? foot;
  final ScrollController? scroll;

  /// The focus of what scrolls, for when the control that had it is gone.
  final FocusNode? ground;

  /// The focus goes to the title as the page opens.
  final bool focused;

  @override
  State<MakeFrame> createState() => _MakeFrameState();
}

class _MakeFrameState extends State<MakeFrame> {
  /// From this width of the page on, there are two columns.
  static const _two = 800.0;
  static const _botColumn = 290.0;
  static const _gap = 24.0;
  static const _fieldsColumn = 560.0;
  static const Stage _beside = (width: 176, height: 176, face: 168);

  final _title = FocusNode(debugLabel: 'the title of the page', skipTraversal: true);
  final _ownGround = FocusNode(debugLabel: 'what scrolls', skipTraversal: true);

  // A device that opens or closes keeps the fields, and the focus in them.
  final _bot = GlobalKey();
  final _fields = GlobalKey();

  @override
  void initState() {
    super.initState();
    if (!widget.focused) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _title.requestFocus();
    });
  }

  @override
  void dispose() {
    _title.dispose();
    _ownGround.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final beside = context.shellWidth.beside;
    final safe = MediaQuery.paddingOf(context);
    final line = BorderSide(color: color.border, width: Sizes.border);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: widget.title,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: talk.background,
          border: beside ? Border(left: line) : null,
        ),
        // Over the keyboard of a phone, with the button at the foot.
        child: Padding(
          padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DecoratedBox(
                decoration: BoxDecoration(
                  color: talk.top,
                  border: Border(bottom: line),
                ),
                child: ConstrainedBox(
                  constraints: BoxConstraints(minHeight: (beside ? Sizes.talkTopWide : Sizes.talkTop) + safe.top),
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(beside ? 16 : 2, 4 + safe.top, beside ? 16 : 12, 4),
                    child: _header(context),
                  ),
                ),
              ),
              Expanded(
                child: Focus(
                  focusNode: widget.ground ?? _ownGround,
                  child: LayoutBuilder(builder: _body),
                ),
              ),
              if (widget.foot case final foot?)
                DecoratedBox(
                  decoration: BoxDecoration(border: Border(top: line)),
                  child: Padding(padding: EdgeInsets.fromLTRB(16, 10, 16, 12 + safe.bottom), child: foot),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _header(BuildContext context) {
    final beside = context.shellWidth.beside;
    return LayoutBuilder(
      builder: (context, box) => Row(
        children: [
          Transform.translate(
            offset: Offset(beside ? -12 : 0, 0),
            child: IconButtonOf(Pic.arrowLeft, label: widget.back, onPress: widget.onBack, size: 23, width: 46),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Focus(
                  focusNode: _title,
                  child: Semantics(
                    header: true,
                    child: Text(widget.title, style: TextStyles.title.copyWith(color: context.fold.color.text)),
                  ),
                ),
                if (widget.under case final under?)
                  Semantics(
                    liveRegion: true,
                    child: Text(under, style: TextStyles.situation.copyWith(color: context.talk.support)),
                  ),
              ],
            ),
          ),
          if (widget.aside case final aside?)
            Padding(
              padding: const EdgeInsets.only(left: 12),
              child: ConstrainedBox(
                constraints: BoxConstraints(maxWidth: box.maxWidth * 0.65),
                child: aside,
              ),
            ),
        ],
      ),
    );
  }

  Widget _body(BuildContext context, BoxConstraints box) {
    final beside = context.shellWidth.beside;
    final two = box.maxWidth >= _two;
    final stays = widget.stays && !two;
    final low = MediaQuery.heightOf(context) <= 700;
    final stage = two
        ? _beside
        : stays && low
        ? (width: 76.0, height: 76.0, face: 72.0)
        : widget.stage;
    final bot = KeyedSubtree(
      key: _bot,
      child: ColoredBox(
        color: context.talk.background,
        child: widget.bot(context, stage, two: two),
      ),
    );
    final fields = KeyedSubtree(
      key: _fields,
      child: widget.fields(context, two: two),
    );
    Widget centred(Widget child) => Center(
      heightFactor: 1,
      child: ConstrainedBox(constraints: const BoxConstraints(maxWidth: 680), child: child),
    );
    final side = (box.maxWidth - _botColumn - _gap - _fieldsColumn) / 2;
    return CustomScrollView(
      controller: widget.scroll,
      slivers: [
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (!stays) SizedBox(height: beside ? 18 : 12),
              // Beside the list, the list says it.
              if (!beside) const ConnectionBanner(),
              for (final each in widget.first ?? const <Widget>[]) centred(each),
            ],
          ),
        ),
        if (two)
          SliverPadding(
            padding: EdgeInsets.symmetric(horizontal: side > 0 ? side : 0),
            sliver: SliverCrossAxisGroup(
              slivers: [
                SliverConstrainedCrossAxis(
                  maxExtent: _botColumn,
                  sliver: PinnedHeaderSliver(
                    child: Padding(
                      padding: EdgeInsets.only(top: widget.stays ? 8 : 24),
                      child: bot,
                    ),
                  ),
                ),
                const SliverConstrainedCrossAxis(maxExtent: _gap, sliver: SliverToBoxAdapter()),
                SliverToBoxAdapter(child: fields),
              ],
            ),
          )
        else ...[
          if (stays) PinnedHeaderSliver(child: bot) else SliverToBoxAdapter(child: centred(bot)),
          SliverToBoxAdapter(child: centred(fields)),
        ],
        SliverPadding(
          padding: EdgeInsets.only(bottom: 24 + (widget.foot == null ? MediaQuery.paddingOf(context).bottom : 0)),
        ),
      ],
    );
  }
}
