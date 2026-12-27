import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/channels.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/carry.dart';
import '../../ui/channel_faces.dart';
import '../../ui/glass.dart';
import '../../ui/icon.dart';
import '../../ui/moved.dart';
import '../../ui/peek.dart';
import '../../ui/press.dart';
import '../../ui/round_button.dart';
import '../../ui/said.dart';
import '../../ui/sign.dart';
import '../../words/routines_pt_br.dart';
import '../../words/sentences.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../bot_folder/folder_trail.dart';
import '../edit_bot/bot_pages.dart';
import '../look/theme_name.dart';
import '../talk/facts.dart';
import '../talk/filled.dart';
import '../talk/memory.dart';
import '../talk/talk_header.dart' show situationOf;

/// The profile over the conversation: what closes it, and how much of it has come.
typedef OverTalk = ({VoidCallback onClose, Animation<double> arrives});

/// Who the owner talks to, and what the request that waits involves: `Panel.tsx`. It stands beside the conversation on
/// the widest windows, and [over] it on the others. The answers themselves stay in the letter.
class PanelScreen extends StatelessWidget {
  const PanelScreen(this.channelId, {this.over, super.key});
  final ChannelId channelId;
  final OverTalk? over;

  @override
  Widget build(BuildContext context) => Select(
    (state) => switch (talkIn(state, channelId)) {
      null => null,
      final channel => switch (directBot(state, channel)) {
        null => (paint: BotPaint.channel, name: channelName(state, channel), botId: null),
        final bot => (paint: paintOf(bot.look), name: spokenName(bot), botId: bot.botId),
      },
    },
    builder: (context, of, _) => of == null
        ? const SizedBox.shrink()
        : TalkGround(
            paint: of.paint,
            child: _Ground(
              label: t.bot.details(of.name),
              over: over,
              child: switch (of.botId) {
                null => _Members(channelId, name: over == null ? null : of.name),
                final botId => _AboutBot(channelId, key: ValueKey(botId), botId: botId, isOver: over != null),
              },
            ),
          ),
  );
}

class _Ground extends StatefulWidget {
  const _Ground({required this.label, required this.over, required this.child});
  final String label;
  final OverTalk? over;
  final Widget child;

  @override
  State<_Ground> createState() => _GroundState();
}

class _GroundState extends State<_Ground> {
  final _close = FocusNode(debugLabel: 'what closes the profile');

  @override
  void initState() {
    super.initState();
    if (widget.over == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _close.requestFocus();
    });
  }

  @override
  void dispose() {
    _close.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final safe = MediaQuery.paddingOf(context);
    final over = widget.over;
    final side = over == null ? 12.0 : 17.0;
    final color = over == null ? context.talk.panel : context.talk.background;
    final page = SingleChildScrollView(
      padding: EdgeInsets.fromLTRB(side, safe.top + (over == null ? 20 : _start), side, safe.bottom + 22),
      child: Center(
        heightFactor: 1,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _widest),
          child: over == null ? widget.child : _Arrives(over.arrives, color: color, child: widget.child),
        ),
      ),
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: widget.label,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: color,
          border: over == null || context.shellWidth.beside
              ? Border(
                  left: BorderSide(color: context.fold.color.border, width: Sizes.border),
                )
              : null,
        ),
        child: over == null
            ? page
            : Stack(
                fit: StackFit.expand,
                children: [
                  page,
                  Positioned(
                    left: 0,
                    right: 0,
                    top: 0,
                    height: safe.top + _start,
                    child: Fades.top(color: color),
                  ),
                  Positioned(
                    left: Sizes.headSide,
                    top: safe.top + Sizes.headTop,
                    child: RoundButton(Pic.close, label: t.profile.close, focusNode: _close, onPress: over.onClose),
                  ),
                ],
              ),
      ),
    );
  }

  /// Under the button.
  static const _start = 60.0;
  static const _widest = 520.0;
}

/// Tells the parts of the profile how much of it has come.
class _Arrives extends InheritedWidget {
  const _Arrives(this.arrives, {required this.color, required super.child});
  final Animation<double> arrives;
  final Color color;

  @override
  bool updateShouldNotify(_Arrives old) => old.arrives != arrives || old.color != color;
}

/// Comes from [by] under its place, [after] so many milliseconds.
class _Rises extends StatelessWidget {
  const _Rises({required this.by, required this.after, required this.child});
  final double by;
  final int after;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final page = context.dependOnInheritedWidgetOfExactType<_Arrives>();
    if (page == null) return child;
    final arrives = page.arrives;
    return Moved(
      listens: arrives,
      veil: page.color,
      away: (_) {
        if (arrives.isCompleted) return inPlace;
        final since = (arrives as AnimationController).duration! * arrives.value - Duration(milliseconds: after);
        final left = 1 - Motion.reveal.transform((since.inMicroseconds / Motion.rise.inMicroseconds).clamp(0, 1));
        return (by: Offset(0, by * left), scale: 1, turn: 0, veil: left);
      },
      child: child,
    );
  }
}

/// Rows that belong together, on a ground of their own, with a line between each two. [at]: its place among the groups.
class _Group extends StatelessWidget {
  const _Group({required this.children, required this.at, this.name});
  final String? name;
  final int at;
  final List<Widget> children;

  static const _radius = BorderRadius.all(Radius.circular(Sizes.sheetRadius));

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return _Rises(
      by: 13,
      after: 90 + 50 * min(at, 3),
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        child: Padding(
          padding: const EdgeInsets.only(top: 12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (name case final name?)
                Padding(
                  padding: const EdgeInsets.fromLTRB(_Row.side, 6, _Row.side, 7),
                  child: Semantics(
                    header: true,
                    child: Text(name, style: TextStyles.group.copyWith(color: context.talk.support)),
                  ),
                ),
              DecoratedBox(
                decoration: BoxDecoration(color: color.wash, borderRadius: _radius),
                child: ClipRRect(
                  borderRadius: _radius,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final (i, child) in children.indexed) ...[
                        if (i > 0)
                          Padding(
                            padding: const EdgeInsets.symmetric(horizontal: _Row.side),
                            child: ColoredBox(
                              color: color.edge,
                              child: const SizedBox(height: Sizes.border),
                            ),
                          ),
                        child,
                      ],
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A row of a [_Group]. It opens something, where [onPress] says what.
class _Row extends StatelessWidget {
  const _Row({required this.children, this.onPress, super.key});
  final List<Widget> children;
  final VoidCallback? onPress;

  static const side = 14.0;

  @override
  Widget build(BuildContext context) {
    final row = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.panelRow),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: side, vertical: 6),
        child: Row(
          spacing: 11,
          children: [
            ...children,
            if (onPress != null) PicIcon(Pic.chevronRight, size: 15, color: context.talk.support),
          ],
        ),
      ),
    );
    return switch (onPress) {
      null => MergeSemantics(child: row),
      final onPress => Press(hoverColor: context.fold.color.wash, onPress: onPress, child: row),
    };
  }
}

/// What a bot has, and what that is.
class _Fact extends StatelessWidget {
  const _Fact(this.pic, this.name, this.value, {this.onPress});
  final Pic pic;
  final String name;
  final String value;
  final VoidCallback? onPress;

  @override
  Widget build(BuildContext context) => _Row(
    onPress: onPress,
    children: [
      PicIcon(pic, size: 20, stroke: 1.75, color: context.talk.support),
      // The value goes under the name when there is no room for both.
      Expanded(
        child: Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 11,
          children: [
            Text(name, style: TextStyles.choice.copyWith(color: context.fold.color.text)),
            Said(value, style: TextStyles.hint.copyWith(color: context.talk.support)),
          ],
        ),
      ),
    ],
  );
}

class _Item extends StatelessWidget {
  const _Item({required this.title, required this.lines});
  final String title;
  final List<String> lines;

  @override
  Widget build(BuildContext context) => _Row(
    children: [
      Expanded(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Said(title, style: TextStyles.hintStrong.copyWith(color: context.fold.color.text)),
            for (final line in lines) Said(line, style: TextStyles.hint.copyWith(color: context.talk.support)),
          ],
        ),
      ),
    ],
  );
}

VoidCallback _opens(BuildContext context, AppRoute route) =>
    () => RouterScope.of(context).go(route, beside: context.shellWidth.beside);

class _Members extends StatelessWidget {
  const _Members(this.channelId, {required this.name});
  final ChannelId channelId;

  /// Null: the conversation says it, beside this.
  final String? name;

  @override
  Widget build(BuildContext context) => Select<List<BotId>>(
    (state) => [
      for (final id in talkIn(state, channelId)?.botIds ?? const <BotId>[])
        if (botById(state, id) != null) id,
    ],
    same: listEquals,
    builder: (context, bots, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (name case final name?)
          _Rises(
            by: 8,
            after: 75,
            child: _Name(name, style: TextStyles.role.copyWith(color: context.fold.color.text)),
          ),
        _Group(
          name: t.channel.here,
          at: 0,
          children: [for (final id in bots) _Member(id, key: ValueKey(id))],
        ),
      ],
    ),
  );
}

/// A bot of the channel. It opens the bot's own conversation, where it has one.
class _Member extends StatelessWidget {
  const _Member(this.botId, {super.key});
  final BotId botId;

  @override
  Widget build(BuildContext context) => Select(
    (state) => (
      bot: botById(state, botId),
      own: channelOfBot(state, botId)?.channelId,
      asks: state.requests.where((request) => request.botId == botId).firstOrNull,
    ),
    builder: (context, member, _) {
      final (:bot, :own, :asks) = member;
      if (bot == null) return const SizedBox.shrink();
      final support = context.talk.support;
      return _Row(
        onPress: own == null ? null : _opens(context, TalkRoute(own)),
        children: [
          Avatar(bot, size: 36),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Said.bot(
                  bot,
                  lines: 1,
                  style: TextStyles.hintStrong.copyWith(color: context.fold.color.text),
                  beside: TextStyles.situation.copyWith(color: support),
                ),
                Said(
                  asks == null ? activityText(bot.activity) : inFull(asks.summary.value),
                  lines: 1,
                  style: TextStyles.hint.copyWith(color: support),
                ),
              ],
            ),
          ),
          if (bot.activity == BotActivityKnown.error)
            const Sign(SignKind.stopped, onSelected: true)
          else if (asks != null)
            const Sign(SignKind.question, onSelected: true),
        ],
      );
    },
  );
}

class _Name extends StatelessWidget {
  const _Name(this.text, {required this.style});
  final String text;
  final TextStyle style;

  @override
  Widget build(BuildContext context) =>
      Text(text, textAlign: TextAlign.center, textDirection: directionOf(text), style: style);
}

class _AboutBot extends StatefulWidget {
  const _AboutBot(this.channelId, {required this.botId, required this.isOver, super.key});
  final ChannelId channelId;
  final BotId botId;
  final bool isOver;

  @override
  State<_AboutBot> createState() => _AboutBotState();
}

class _AboutBotState extends State<_AboutBot> {
  Cancel? _release;

  @override
  void initState() {
    super.initState();
    final client = ClientScope.of(context).client;
    onceHere(() => _release = client.showSettings(widget.botId));
  }

  @override
  void dispose() {
    _release?.call();
    super.dispose();
  }

  void _edit() {
    if (widget.isOver) PageMemory.of(context).one(TalkMemory.new).profile = widget.channelId;
    openBotEdit(context, widget.botId, back: widget.channelId);
  }

  Widget _who(BuildContext context, Bot bot, {required bool canEdit}) {
    final color = context.fold.color;
    final support = TextStyles.hint.copyWith(color: context.talk.support);
    final face = Avatar(bot, size: Sizes.panelBot);
    return Column(
      children: [
        // The face over the conversation is that of its header, which came here.
        widget.isOver ? CarryPoint(id: bot.botId.value, place: FacePlace.profile, child: face) : face,
        _Rises(
          by: 8,
          after: 75,
          child: Padding(
            padding: const EdgeInsets.only(top: 7),
            child: _Name(bot.job ?? bot.name, style: TextStyles.role.copyWith(color: color.text)),
          ),
        ),
        _Rises(
          by: 8,
          after: 95,
          child: Column(
            children: [
              if (bot.job != null) _Name(bot.name, style: support),
              if (bot.role.isNotEmpty && bot.role != bot.job) _Name(bot.role, style: support),
            ],
          ),
        ),
        if (canEdit)
          Padding(
            padding: const EdgeInsets.only(top: 12, bottom: 8),
            child: _Edit(bot, onPress: _edit),
          ),
      ],
    );
  }

  Widget _facts(BuildContext context, _Facts facts) => _Group(
    at: 0,
    children: [
      if (facts.folder case final folder?) _Fact(Pic.folder, t.profile.folder, writtenPath(folder)),
      Now(
        (_, now) => _Fact(
          Pic.bot,
          t.profile.state,
          situationOf(
            channel: facts.channel,
            bot: facts.bot,
            removed: facts.removed,
            waitsSince: facts.waitsSince,
            now: now,
          ),
        ),
      ),
      if (facts.tasks case final open?)
        _Fact(
          Pic.tasks,
          taskWords.all,
          taskWords.open(open),
          onPress: _opens(context, TasksRoute(of: facts.bot.botId)),
        ),
      if (facts.routines case (:final all, :final paused))
        _Fact(
          Pic.clock,
          routineWords.all,
          routineWords.count(all, paused),
          onPress: _opens(context, RoutinesRoute(of: facts.bot.botId)),
        ),
      _Fact(Pic.star, t.profile.favorite, facts.bot.pinned ? t.profile.yes : t.profile.no),
    ],
  );

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Select<_Facts?>(
        (state) {
          final channel = talkIn(state, widget.channelId);
          final bot = botOf(state, widget.channelId);
          if (channel == null || bot == null) return null;
          final removed = removedIn(state, widget.channelId);
          return (
            channel: channel,
            bot: bot,
            removed: removed,
            folder: state.settings[bot.botId]?.settings?.folder,
            waitsSince: state.requests.where((request) => request.channelId == widget.channelId).firstOrNull?.openedAt,
            canEdit: removed == null && hasEditPage(state, bot),
            tasks: hasTasks(state) ? state.tasks.openList.tasks.where((task) => task.botId == bot.botId).length : null,
            routines: _routinesOf(state, bot.botId),
          );
        },
        same: _sameFacts,
        builder: (context, facts, _) => facts == null
            ? const SizedBox.shrink()
            : Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  _who(context, facts.bot, canEdit: facts.canEdit),
                  _facts(context, facts),
                ],
              ),
      ),
      Select(
        (state) {
          final request = state.requests.where((request) => request.channelId == widget.channelId).firstOrNull;
          return (request: request, read: request == null ? null : readOf(state, request.requestId));
        },
        same: (a, b) => identical(a.request, b.request) && identical(a.read, b.read),
        builder: (context, waiting, _) {
          final (:request, :read) = waiting;
          if (request == null) return const SizedBox.shrink();
          final answers = read == null ? const <(String, String)>[] : whatAnswersDo(read);
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _Group(
                name: t.bot.request,
                at: 1,
                children: [
                  Now(
                    (context, now) => _Item(
                      title: inFull(request.summary.value),
                      lines: [
                        waitsSince(request.openedAt, now),
                        if (read != null) t.request.machine(isolate(displayName(read.machine))),
                      ],
                    ),
                  ),
                ],
              ),
              if (answers.isNotEmpty)
                _Group(
                  name: t.bot.answers,
                  at: 2,
                  children: [
                    for (final (answer, does) in answers) _Item(title: answer, lines: [does]),
                  ],
                ),
            ],
          );
        },
      ),
      Select<List<Channel>>(
        (state) {
          final bot = botOf(state, widget.channelId);
          return [
            for (final channel in state.channels)
              if (bot != null &&
                  channel.channelId != widget.channelId &&
                  channel.botIds.contains(bot.botId) &&
                  directBot(state, channel) == null)
                channel,
          ];
        },
        same: _sameChannels,
        builder: (context, channels, _) => channels.isEmpty
            ? const SizedBox.shrink()
            : _Group(
                name: t.bot.channels,
                at: 1,
                children: [
                  for (final channel in channels)
                    _Row(
                      key: ValueKey(channel.channelId),
                      onPress: _opens(context, TalkRoute(channel.channelId)),
                      children: [
                        ChannelFaces(channel.botIds, around: context.talk.panel),
                        Expanded(
                          child: Said(
                            channelName(ClientScope.of(context).state, channel),
                            lines: 1,
                            style: TextStyles.hintStrong.copyWith(color: context.fold.color.text),
                          ),
                        ),
                      ],
                    ),
                ],
              ),
      ),
      if (widget.isOver)
        _Group(
          at: 1,
          children: [
            ListenableBuilder(
              listenable: context.themes,
              builder: (context, _) => _Fact(
                Pic.sliders,
                t.settings.look,
                context.themes.choice.word,
                onPress: _opens(context, FixedRoute.look),
              ),
            ),
          ],
        ),
    ],
  );

  /// Null: the service has none, or they were not read yet.
  static ({int all, int paused})? _routinesOf(ClientState state, BotId bot) {
    if (!hasRoutines(state) || !state.routines.list.isRead) return null;
    final its = state.routines.list.routines.where((routine) => routine.plan.botId == bot);
    return (all: its.length, paused: its.where((routine) => routine.state is RoutinePause).length);
  }

  static bool _sameFacts(_Facts? a, _Facts? b) => a == null || b == null
      ? a == b
      : identical(a.bot, b.bot) &&
            identical(a.removed, b.removed) &&
            a.folder == b.folder &&
            a.waitsSince == b.waitsSince &&
            a.canEdit == b.canEdit &&
            a.tasks == b.tasks &&
            a.routines == b.routines;

  /// A message that came to one changes nothing here.
  static bool _sameChannels(List<Channel> a, List<Channel> b) =>
      a.length == b.length &&
      Iterable<int>.generate(a.length).every(
        (at) =>
            a[at].channelId == b[at].channelId && a[at].name == b[at].name && listEquals(a[at].botIds, b[at].botIds),
      );
}

typedef _Facts = ({
  Channel channel,
  Bot bot,
  RemovedBot? removed,
  FolderPath? folder,
  Timestamp? waitsSince,
  bool canEdit,
  int? tasks,
  ({int all, int paused})? routines,
});

class _Edit extends StatelessWidget {
  const _Edit(this.bot, {required this.onPress});
  final Bot bot;
  final VoidCallback onPress;

  static const _radius = BorderRadius.all(Radius.circular(Sizes.touch / 2));

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: color.wash,
        border: Border.all(color: color.edge),
        borderRadius: _radius,
      ),
      child: Press(
        onPress: onPress,
        radius: _radius,
        hoverColor: color.wash,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: Sizes.touch),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 4),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 7,
              children: [
                PicIcon(Pic.pencil, size: 17, stroke: 1.75, color: color.text),
                Flexible(
                  child: Text(t.editBot.open(isolate(bot.name)), style: TextStyles.choice.copyWith(color: color.text)),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Each answer the letter offers, and what the bot does with it. The options of a question say it themselves.
List<(String, String)> whatAnswersDo(BotRequest request) {
  final (:approvals, :refusals) = offeredAnswers(request);
  final only = onlyQuestion(request);
  final does = t.request.does;
  return [
    if (only == null)
      for (final approval in approvals)
        (
          t.request.approve(approval),
          switch (approval) {
            ApprovalKnown.approveOnce => does.approveOnce,
            ApprovalKnown.approveForSession => does.approveForSession,
            ApprovalKnown.reply => does.reply,
          },
        )
    else
      for (final QuestionOption(:label, :description) in only.options)
        if (description.isNotEmpty) (inFull(label), inFull(description)),
    for (final refusal in refusals)
      (
        t.request.refuse(refusal),
        switch (refusal) {
          RefusalKnown.deny => does.deny,
          RefusalKnown.denyWithNote => does.denyWithNote,
          RefusalKnown.cancelTask => does.cancelTask,
          RefusalKnown.dismiss => does.dismiss,
        },
      ),
  ];
}
