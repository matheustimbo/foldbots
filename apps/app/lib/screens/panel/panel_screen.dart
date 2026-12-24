import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/channel_faces.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../ui/sign.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../talk/facts.dart';
import '../talk/filled.dart';

/// Who the owner talks to, beside the conversation on the widest windows, and what the request that waits involves:
/// `Panel.tsx`. The answers themselves stay in the letter.
class PanelScreen extends StatelessWidget {
  const PanelScreen(this.channelId, {super.key});
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Select(
    (state) => switch (talkIn(state, channelId)) {
      null => null,
      final channel => switch (directBot(state, channel)) {
        null => (paint: BotPaint.channel, name: channelName(state, channel), isBot: false),
        final bot => (paint: paintOf(bot.look), name: spokenName(bot), isBot: true),
      },
    },
    builder: (context, of, _) => of == null
        ? const SizedBox.shrink()
        : TalkGround(
            paint: of.paint,
            child: _Ground(label: t.bot.details(of.name), child: of.isBot ? _AboutBot(channelId) : _Members(channelId)),
          ),
  );
}

class _Ground extends StatelessWidget {
  const _Ground({required this.label, required this.child});
  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: label,
    child: DecoratedBox(
      decoration: BoxDecoration(
        color: context.talk.panel,
        border: Border(
          left: BorderSide(color: context.fold.color.border, width: Sizes.border),
        ),
      ),
      child: SingleChildScrollView(
        padding: EdgeInsets.only(top: 20 + MediaQuery.paddingOf(context).top, bottom: 20),
        child: child,
      ),
    ),
  );
}

class _Section extends StatelessWidget {
  const _Section({required this.name, required this.children});
  final String name;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    child: Padding(
      padding: const EdgeInsets.only(top: 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 0, 20, 5),
            child: Semantics(
              header: true,
              child: Text(name, style: TextStyles.group.copyWith(color: context.talk.support)),
            ),
          ),
          ...children,
        ],
      ),
    ),
  );
}

class _Item extends StatelessWidget {
  const _Item({required this.title, required this.lines});
  final String title;
  final List<String> lines;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Padding(
      padding: const EdgeInsets.fromLTRB(20, 5, 20, 6),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Said(title, style: TextStyles.hintStrong.copyWith(color: context.fold.color.text)),
          for (final line in lines) Said(line, style: TextStyles.hint.copyWith(color: context.talk.support)),
        ],
      ),
    ),
  );
}

/// A row that opens a conversation, where there is one to open.
class _PanelRow extends StatelessWidget {
  const _PanelRow({required this.opens, required this.children, super.key});
  final ChannelId? opens;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final row = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Sizes.panelRow),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 2, 20, 2),
        child: Row(spacing: 9, children: children),
      ),
    );
    return switch (opens) {
      null => MergeSemantics(child: row),
      final channelId => Press(
        hoverColor: context.fold.color.hover,
        onPress: () => RouterScope.of(context).go(TalkRoute(channelId), beside: context.shellWidth.beside),
        child: row,
      ),
    };
  }
}

class _Members extends StatelessWidget {
  const _Members(this.channelId);
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Select<List<BotId>>(
    (state) => [
      for (final id in talkIn(state, channelId)?.botIds ?? const <BotId>[])
        if (botById(state, id) != null) id,
    ],
    same: listEquals,
    builder: (context, bots, _) => _Section(
      name: t.channel.here,
      children: [for (final id in bots) _Member(id, key: ValueKey(id))],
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
      return _PanelRow(
        opens: own,
        children: [
          Padding(padding: const EdgeInsets.symmetric(horizontal: 5), child: Avatar(bot, size: 36)),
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

class _AboutBot extends StatelessWidget {
  const _AboutBot(this.channelId);
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Select(
        (state) => botOf(state, channelId),
        builder: (context, bot, _) => bot == null
            ? const SizedBox.shrink()
            : Padding(
                padding: const EdgeInsets.fromLTRB(24, 0, 24, 6),
                child: Column(
                  spacing: 12,
                  children: [
                    Avatar(bot, size: Sizes.panelBot),
                    if (bot.role.isNotEmpty)
                      Text(
                        bot.role,
                        textAlign: TextAlign.center,
                        textDirection: directionOf(bot.role),
                        style: TextStyles.hint.copyWith(color: context.fold.color.text),
                      ),
                  ],
                ),
              ),
      ),
      Select(
        (state) {
          final request = state.requests.where((request) => request.channelId == channelId).firstOrNull;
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
              _Section(
                name: t.bot.request,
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
                _Section(
                  name: t.bot.answers,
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
          final bot = botOf(state, channelId);
          return [
            for (final channel in state.channels)
              if (bot != null &&
                  channel.channelId != channelId &&
                  channel.botIds.contains(bot.botId) &&
                  directBot(state, channel) == null)
                channel,
          ];
        },
        same: _sameChannels,
        builder: (context, channels, _) => channels.isEmpty
            ? const SizedBox.shrink()
            : _Section(
                name: t.bot.channels,
                children: [
                  for (final channel in channels)
                    _PanelRow(
                      key: ValueKey(channel.channelId),
                      opens: channel.channelId,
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
    ],
  );

  /// A message that came to one changes nothing here.
  static bool _sameChannels(List<Channel> a, List<Channel> b) =>
      a.length == b.length &&
      Iterable<int>.generate(a.length).every(
        (at) =>
            a[at].channelId == b[at].channelId && a[at].name == b[at].name && listEquals(a[at].botIds, b[at].botIds),
      );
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
