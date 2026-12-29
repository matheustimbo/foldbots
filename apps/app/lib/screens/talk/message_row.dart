import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../shell/layout.dart';
import '../../store/answerers.dart';
import '../../store/select.dart';
import '../../text/marks.dart';
import '../../text/names.dart';
import '../../text/shown_files.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/bot_text.dart';
import '../../ui/card.dart';
import '../../ui/confirm.dart';
import '../../ui/moved.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../ui/shown_picture.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'boxes.dart';
import 'facts.dart';
import 'routine_balloon.dart';
import 'talk_motion.dart';
import 'who_answers.dart';

/// The letters of a conversation, a little larger where it has more room.
TextStyle talkText(BuildContext context) => context.shellWidth.placesAside ? TextStyles.talkWide : TextStyles.talk;

/// A text of the owner's, in their own balloon.
class OwnBalloon extends StatelessWidget {
  const OwnBalloon(this.text, {this.id, this.to, this.isFailed = false, this.under = const [], super.key});
  final String text;

  /// The bots it is for. Null: all of them, or nobody knows.
  final List<BotId>? to;

  /// Of its message, or of the request it answers, for as long as it may move. Null: it never does.
  final Object? id;
  final bool isFailed;

  /// What the app says of it, and the ways out.
  final List<Widget> under;

  static const _radius = BorderRadius.only(
    topLeft: Radius.circular(Sizes.balloonRadius),
    topRight: Radius.circular(Sizes.balloonRadius),
    bottomLeft: Radius.circular(Sizes.balloonRadius),
    bottomRight: Radius.circular(Sizes.balloonCorner),
  );

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    // A little more room around it than between the lines of a bot.
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.end,
        spacing: 4,
        children: [
          if (to case final to?) SentTo(to),
          if (text.isNotEmpty || under.isEmpty)
            PartOfWidth(
              part: 0.86,
              max: Sizes.ownMax,
              child: _moves(
                context,
                DecoratedBox(
                  decoration: BoxDecoration(
                    color: talk.own,
                    borderRadius: _radius,
                    boxShadow: [
                      if (isFailed) ...[
                        BoxShadow(color: context.fold.color.stoppedTalk, spreadRadius: 4),
                        BoxShadow(color: talk.background, spreadRadius: 2),
                      ],
                    ],
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
                    child: Semantics(
                      container: true,
                      child: Said(text, style: talkText(context).copyWith(color: talk.ownText)),
                    ),
                  ),
                ),
              ),
            ),
          ...under,
        ],
      ),
    );
  }

  Widget _moves(BuildContext context, Widget balloon) => switch ((TalkMotion.maybeOf(context), id)) {
    (final motion?, final id?) => Drawing(listens: motion.ofBalloons, as: motion.ofBalloon(id), child: balloon),
    _ => balloon,
  };
}

/// What the owner wrote in a message with pictures: the service ends its text with a line of one character for each.
String captionOf(Message message) {
  final text = message.text.runes;
  final caption = String.fromCharCodes(text.take(max(0, text.length - (message.fileCount ?? 0))));
  return caption.endsWith('\n') ? caption.substring(0, caption.length - 1) : caption;
}

/// A text of the owner's on its way, or that did not go.
class OutgoingMessage extends StatelessWidget {
  const OutgoingMessage(this.outgoing, {required this.mayRetry, super.key});
  final OutgoingText outgoing;

  /// The conversation still takes messages.
  final bool mayRetry;

  @override
  Widget build(BuildContext context) {
    final OutgoingText(:id, :text, :to, :status, :attachments) = outgoing;
    final client = ClientScope.of(context).client;
    final note = TextStyles.note.copyWith(color: context.fold.color.text);
    return OwnBalloon(
      text,
      id: id,
      to: to,
      isFailed: status is Failed,
      under: [
        for (final (index, picture) in attachments.indexed)
          SentPicture(
            client.fileHere(FileId(picture.attachmentId.value)),
            words: '${t.conversation.picture.sent} ${index + 1}',
          ),
        ...switch (status) {
          Sending() => [
            SelectionContainer.disabled(
              child: Text(t.conversation.sending, style: note.copyWith(color: context.talk.dates)),
            ),
          ],
          Accepted() => const [],
          Failed(:final reason) => [
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: Sizes.ownMax),
                child: SelectionContainer.disabled(
                  child: Wrap(
                    alignment: WrapAlignment.end,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    spacing: 14,
                    children: [
                      Semantics(
                        container: true,
                        liveRegion: true,
                        child: Text(
                          notSentText(reason),
                          textAlign: TextAlign.right,
                          style: note.copyWith(color: context.fold.color.stoppedTalk),
                        ),
                      ),
                      if (mayRetry && isRetryable(reason))
                        WordsLink(t.conversation.retry, style: note, onPress: () => client.retry(id)),
                      Confirm.link(
                        of: '${id.value} $text',
                        says: t.conversation.dismiss,
                        does: t.confirm.discardDoes,
                        style: note,
                        onConfirm: () => client.dismiss(id),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        },
      ],
    );
  }
}

/// Words with a line under them, that do something here.
class WordsLink extends StatelessWidget {
  const WordsLink(this.says, {required this.onPress, required this.style, this.onBegan, super.key});
  final ValueChanged<Duration>? onBegan;
  final String says;
  final VoidCallback onPress;
  final TextStyle style;

  @override
  Widget build(BuildContext context) => Press(
    onBegan: onBegan,
    onPress: onPress,
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 32),
      child: Align(
        widthFactor: 1,
        heightFactor: 1,
        child: Text(says, style: style.copyWith(decoration: TextDecoration.underline)),
      ),
    ),
  );
}

/// One message of the conversation, by whoever wrote it.
class MessageView extends StatelessWidget {
  const MessageView({
    required this.writer,
    required this.message,
    required this.inChannel,
    required this.own,
    super.key,
  });
  final Writer writer;
  final Message message;
  final bool inChannel;

  /// The bot whose conversation it is.
  final BotId? own;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final attached = message.attachments.isEmpty ? null : t.conversation.attachments(message.attachments.length);
    final writer = this.writer;
    if (writer is OwnerWrote) {
      final to = Answerers.of(context).sentTo(message.commandId);
      if ((message.fileCount ?? 0) > 0) {
        return Select(
          (s) => s.files[message.messageId],
          builder: (context, files, _) {
            final caption = files.isEmpty ? message.text : captionOf(message);
            return OwnBalloon(
              caption,
              id: message.messageId,
              to: to,
              under: [
                for (final (index, file) in files.indexed)
                  ShownPicture(file, words: '${t.conversation.picture.sent} ${index + 1}', key: ValueKey(file.fileId)),
              ],
            );
          },
        );
      }
      return OwnBalloon(
        message.text,
        id: message.messageId,
        to: to,
        under: [if (attached != null) Text(attached, style: TextStyles.note.copyWith(color: talk.dates))],
      );
    }
    if (writer is RoutineWrote) return RoutineBalloon(message, writer: writer);
    // In a bot's own conversation its name is at the top; a screen reader still hears who speaks. Anyone else is named.
    final headed = writer is! BotWrote || writer.bot.botId != own;
    final name = switch (writer) {
      BotWrote(:final bot) => spokenName(bot),
      OtherWrote(:final label) => label,
      OwnerWrote() || RoutineWrote() => '',
    };
    final body = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (headed)
          Padding(
            padding: const EdgeInsets.only(bottom: 4),
            child: _MessageHead(writer: writer, sentAt: message.sentAt, inChannel: inChannel),
          ),
        // On the page itself: only what the owner wrote has a balloon.
        DefaultTextStyle.merge(
          style: talkText(context),
          child: _isDots
              ? Semantics(label: t.conversation.writing, child: const Dots())
              : _WithFiles(
                  message,
                  after: headed
                      ? null
                      : Text(clockTime(message.sentAt), style: TextStyles.clock.copyWith(color: talk.support)),
                ),
        ),
        if (message.state == MessageStateKnown.failed)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Text(failedText(message), style: TextStyles.note.copyWith(color: context.fold.color.stoppedTalk)),
          ),
        if (attached != null)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Text(attached, style: TextStyles.note.copyWith(color: talk.support)),
          ),
      ],
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: headed ? null : name,
      child: !inChannel
          ? body
          : Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  width: Sizes.channelColumn,
                  child: Align(
                    alignment: Alignment.topLeft,
                    child: writer is BotWrote ? Avatar.still(writer.bot, size: Sizes.channelBot) : const _UnknownFace(),
                  ),
                ),
                Expanded(child: body),
              ],
            ),
    );
  }

  bool get _isDots {
    if (message.state != MessageStateKnown.writing) return false;
    return (message.author is BotAuthor ? settled(message.text) : message.text).isEmpty;
  }
}

/// The text of a message, with the files that it shows where the bot put them.
class _WithFiles extends StatelessWidget {
  const _WithFiles(this.message, {this.after});
  final Message message;
  final Widget? after;

  @override
  Widget build(BuildContext context) => Select(
    (state) => state.files[message.messageId],
    builder: (context, files, _) {
      if (files.isEmpty) return MessageText(message, after: after);
      final parts = partsOf(message.text, files);
      final last = parts.lastOrNull;
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Sizes.talkGap,
        children: [
          for (final (at, part) in parts.indexed)
            switch (part) {
              WordsPart(:final text) => MessageText.part(
                message,
                text,
                isOver: part != last,
                after: part == last ? after : null,
                key: ValueKey(at),
              ),
              FilePart(:final file, :final words) => ShownPicture(file, words: words, key: ValueKey(file.fileId)),
            },
          if (last is FilePart) ?after,
        ],
      );
    },
  );
}

class _MessageHead extends StatelessWidget {
  const _MessageHead({required this.writer, required this.sentAt, required this.inChannel});
  final Writer writer;
  final Timestamp sentAt;
  final bool inChannel;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final text = context.fold.color.text;
    final writer = this.writer;
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.end,
      spacing: 7,
      children: [
        switch (writer) {
          BotWrote(:final bot) => Said.bot(
            bot,
            style: TextStyles.strong.copyWith(color: inChannel ? context.fold.row(paintOf(bot.look)).speaker : text),
            beside: TextStyles.situation.copyWith(color: talk.support),
          ),
          OtherWrote(:final label) => Text(label, style: TextStyles.strong.copyWith(color: text)),
          OwnerWrote() || RoutineWrote() => const SizedBox.shrink(),
        },
        Padding(
          padding: const EdgeInsets.only(bottom: 1),
          child: Text(clockTime(sentAt), style: TextStyles.clock.copyWith(color: talk.dates)),
        ),
      ],
    );
  }
}

class _UnknownFace extends StatelessWidget {
  const _UnknownFace();

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: DecoratedBox(
      decoration: BoxDecoration(color: context.talk.balloon, borderRadius: const BorderRadius.all(Radius.circular(12))),
      child: SizedBox.square(
        dimension: Sizes.channelBot,
        child: Center(
          child: Text(
            '?',
            textScaler: TextScaler.noScaling,
            style: TextStyles.strong.copyWith(color: context.talk.support),
          ),
        ),
      ),
    ),
  );
}
