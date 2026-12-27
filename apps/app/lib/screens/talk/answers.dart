import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/answer.dart';
import '../../ui/confirm.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../ui/shared_width.dart';
import '../../words/words.dart';
import 'filled.dart';
import 'lock.dart';
import 'message_row.dart';
import 'words_field.dart';

/// A button of a letter with the look of an answer.
class LetterAnswer extends StatelessWidget {
  const LetterAnswer({
    required this.lock,
    required this.child,
    required this.onPress,
    this.strong = false,
    this.waits,
    this.label,
    this.focusNode,
    super.key,
  });
  final LetterLock lock;

  /// Its words, in the colour of the answer.
  final Widget child;
  final VoidCallback onPress;

  /// The one that the bot recommends.
  final bool strong;

  /// What it still waits for, and then it is off. Null: it can be pressed.
  final String? waits;
  final String? label;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final off = waits != null;
    final face = AnswerFace(
      strong: strong,
      disabled: off,
      child: DefaultTextStyle.merge(
        style: AnswerFace.text.copyWith(color: off ? null : (strong ? talk.strongText : talk.answerText)),
        textAlign: TextAlign.center,
        child: child,
      ),
    );
    if (off) {
      return Semantics(
        container: true,
        hint: waits,
        child: DisabledAnswer(label: label, child: face),
      );
    }
    return LockGate(
      lock: lock,
      child: LetterPress(
        lock: lock,
        onPress: onPress,
        label: label,
        focusNode: focusNode,
        radius: AnswerFace.radius,
        child: face,
      ),
    );
  }
}

/// Beside a question's own answers, another kind of thing: words with a faint line under them.
class _AsideFace extends StatelessWidget {
  const _AsideFace(this.texts, {this.shown = 0, this.color});

  /// It has room for each, and only the one at [shown] is seen.
  final List<String> texts;
  final int shown;
  final Color? color;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: Sizes.touch),
    child: Padding(
      padding: const EdgeInsets.only(right: 14),
      child: Align(
        alignment: Alignment.centerLeft,
        widthFactor: 1,
        heightFactor: 1,
        child: Stack(
          alignment: Alignment.centerLeft,
          children: [
            for (final (at, text) in texts.indexed)
              Visibility.maintain(
                visible: at == shown,
                child: Text(
                  text,
                  style: TextStyles.hint.copyWith(
                    color: color ?? context.talk.support,
                    decoration: TextDecoration.underline,
                    decorationColor: context.talk.border,
                  ),
                ),
              ),
          ],
        ),
      ),
    ),
  );
}

class AsideAnswer extends StatelessWidget {
  const AsideAnswer(this.says, {required this.lock, required this.onPress, this.focusNode, super.key});
  final String says;
  final LetterLock lock;
  final VoidCallback onPress;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => Share(
    of: 0,
    child: LockGate(
      lock: lock,
      child: LetterPress(lock: lock, onPress: onPress, focusNode: focusNode, child: _AsideFace([says])),
    ),
  );
}

/// The answers a request takes, in the service's order: the approvals, then the refusals.
class RequestAnswers extends StatelessWidget {
  const RequestAnswers({
    required this.request,
    required this.about,
    required this.lock,
    required this.waits,
    required this.isDirect,
    required this.onWords,
    required this.onChoose,
    required this.onNote,
    required this.noteButton,
    super.key,
  });
  final BotRequest request;

  /// The request and all of what it asks: a refusal that waits for its second press is of this, and of nothing else.
  final String about;
  final LetterLock lock;

  /// What an approval still waits for, or null.
  final String? waits;

  /// The question has its answers beside it: there is nothing to send.
  final bool isDirect;

  /// Set when the question takes the owner's words, which they write in the conversation's field.
  final VoidCallback? onWords;

  /// What they press, but for a refusal with a note.
  final void Function(ApprovalKnown? approval, RefusalKnown? refusal) onChoose;

  /// The owner writes a note.
  final VoidCallback onNote;
  final FocusNode noteButton;

  static String does(RefusalKnown refusal) => switch (refusal) {
    RefusalKnown.deny => t.request.does.deny,
    RefusalKnown.denyWithNote => t.request.does.denyWithNote,
    RefusalKnown.cancelTask => t.request.does.cancelTask,
    RefusalKnown.dismiss => t.request.does.dismiss,
  };

  @override
  Widget build(BuildContext context) {
    final (:approvals, :refusals) = offeredAnswers(request);
    final detail = request.detail;
    final asks = detail is Questions;
    // With no option to press, writing is the answer.
    final wordsAlone = detail is Questions && detail.questions.firstOrNull?.options.isEmpty == true;
    final stopped = context.fold.color.stoppedTalk;
    Widget refuses(RefusalKnown refusal) {
      final says = t.request.refuse(refusal);
      if (refusal == RefusalKnown.denyWithNote) {
        // It only opens the note: what is sent from there asks first.
        return asks
            ? AsideAnswer(says, lock: lock, onPress: onNote, focusNode: noteButton)
            : LetterAnswer(lock: lock, onPress: onNote, focusNode: noteButton, child: Text(says));
      }
      void confirm() => onChoose(null, refusal);
      if (!asks) {
        return LockGate(
          lock: lock,
          child: Confirm(of: about, says: says, does: does(refusal), onConfirm: confirm),
        );
      }
      return Share(
        of: 0,
        child: LockGate(
          lock: lock,
          child: Confirm.custom(
            of: about,
            says: says,
            does: does(refusal),
            onConfirm: confirm,
            builder: (context, asking, control) => control(
              _AsideFace(
                [says, t.confirm.asks(says)],
                shown: asking.isAsking ? 1 : 0,
                color: asking.isAsking ? stopped : null,
              ),
            ),
          ),
        ),
      );
    }

    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: t.request.answers,
      child: Answers(
        children: [
          if (!isDirect)
            for (final approval in approvals)
              LetterAnswer(
                key: ValueKey(approval),
                lock: lock,
                waits: waits,
                onPress: () => onChoose(approval, null),
                child: Text(t.request.approve(approval)),
              ),
          if (onWords case final onWords?)
            wordsAlone
                ? LetterAnswer(lock: lock, onPress: onWords, child: Text(t.request.inWords))
                : AsideAnswer(t.request.inWords, lock: lock, onPress: onWords),
          for (final refusal in refusals) KeyedSubtree(key: ValueKey(refusal), child: refuses(refusal)),
        ],
      ),
    );
  }
}

/// The note of a refusal, in the place of the answers.
class NoteField extends StatefulWidget {
  const NoteField({
    required this.about,
    required this.botName,
    required this.lock,
    required this.note,
    required this.onNote,
    required this.onSend,
    required this.onBack,
    super.key,
  });
  final String about;
  final String botName;
  final LetterLock lock;
  final String note;
  final ValueChanged<String> onNote;
  final ValueChanged<String> onSend;
  final VoidCallback onBack;

  @override
  State<NoteField> createState() => _NoteFieldState();
}

class _NoteFieldState extends State<NoteField> {
  final _focus = FocusNode(debugLabel: 'the note of a refusal');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final NoteField(:about, :botName, :lock, :note, :onNote, :onSend, :onBack) = widget;
    final label = t.request.note(isolate(botName));
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        ExcludeSemantics(
          child: Text(label, style: TextStyles.note.copyWith(color: context.talk.support)),
        ),
        OwnWords(text: note, label: label, minLines: 3, onChanged: onNote, focusNode: _focus),
        Answers(
          children: [
            LockGate(
              lock: lock,
              child: Confirm(
                of: '$about $note',
                says: t.request.sendNote,
                does: t.request.does.denyWithNote,
                disabled: isBlank(note),
                onConfirm: () => onSend(note.trim()),
              ),
            ),
            LetterAnswer(lock: lock, onPress: onBack, child: Text(t.request.noNote)),
          ],
        ),
      ],
    );
  }
}

/// A box for the owner's words that grows with them.
class OwnWords extends StatefulWidget {
  const OwnWords({
    required this.text,
    required this.label,
    required this.onChanged,
    this.placeholder,
    this.minLines = 1,
    this.focusNode,
    super.key,
  });
  final String text;
  final String label;
  final String? placeholder;
  final int minLines;
  final ValueChanged<String> onChanged;
  final FocusNode? focusNode;

  @override
  State<OwnWords> createState() => _OwnWordsState();
}

class _OwnWordsState extends State<OwnWords> {
  FocusNode? _own;
  late final FocusNode _focus = widget.focusNode ?? (_own = FocusNode(debugLabel: widget.label));

  @override
  void dispose() {
    _own?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _focus,
    builder: (context, child) {
      final ring = _focus.hasPrimaryFocus;
      return DecoratedBox(
        decoration: BoxDecoration(
          color: context.talk.background,
          borderRadius: AnswerFace.radius,
          border: Border.all(
            color: ring ? context.fold.color.focus : context.talk.border,
            width: ring ? 2.5 : Sizes.border,
          ),
        ),
        child: child,
      );
    },
    // Else the conversation, whose text can be selected, takes the tap on its edge, and the focus with it.
    child: GestureDetector(
      behavior: HitTestBehavior.opaque,
      excludeFromSemantics: true,
      supportedDevices: const {PointerDeviceKind.touch},
      onTap: _focus.requestFocus,
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: 48, maxHeight: MediaQuery.heightOf(context) * 0.3),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
          child: WordsField(
            text: widget.text,
            label: widget.label,
            placeholder: widget.placeholder,
            minLines: widget.minLines,
            max: noteMax,
            onChanged: widget.onChanged,
            focusNode: _focus,
          ),
        ),
      ),
    ),
  );
}

/// The options of a letter's only question. Choosing one sends it.
class DirectAnswers extends StatelessWidget {
  const DirectAnswers({
    required this.question,
    required this.recommended,
    required this.lock,
    required this.waits,
    required this.onPick,
    super.key,
  });
  final Question question;

  /// The label of the option the bot recommends.
  final String? recommended;
  final LetterLock lock;
  final String? waits;
  final ValueChanged<String> onPick;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: t.request.answers,
    child: Answers(
      children: [
        for (final QuestionOption(:label, :description) in question.options)
          LetterAnswer(
            key: ValueKey(label),
            lock: lock,
            strong: label == recommended,
            waits: waits,
            label: [
              inFull(label),
              if (label == recommended) t.request.recommended,
              if (description.isNotEmpty) inFull(description),
            ].join(', '),
            onPress: () => onPick(label),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Said(inFull(label)),
                if (description.isNotEmpty) Said(inFull(description), style: TextStyles.note),
              ],
            ),
          ),
      ],
    ),
  );
}

/// One question of several: its options, and the owner's own words where it takes them.
class QuestionFields extends StatelessWidget {
  const QuestionFields({
    required this.question,
    required this.recommended,
    required this.filled,
    required this.isMissing,
    required this.lock,
    required this.onChanged,
    required this.first,
    super.key,
  });
  final Question question;

  /// The label of the option the bot recommends. One the question does not have marks nothing.
  final String? recommended;
  final FilledQuestion filled;
  final bool isMissing;
  final LetterLock lock;
  final ValueChanged<FilledQuestion> onChanged;

  /// Goes on the first thing the owner can fill in.
  final FocusNode first;

  void _toggle(String label) {
    final on = !question.multiple || !filled.chosen.contains(label);
    bool wanted(String each) => each == label ? on : question.multiple && filled.chosen.contains(each);
    onChanged(
      FilledQuestion(
        chosen: [
          for (final option in question.options)
            if (wanted(option.label)) option.label,
        ],
        ownWords: filled.ownWords,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final Question(:header, :prompt, :options, :multiple, :ownWords, :required_) = question;
    final small = TextStyles.note.copyWith(color: context.talk.support);
    final hints = [
      if (options.isNotEmpty) multiple ? t.request.many : t.request.one,
      if (!required_) t.request.optional,
    ];
    final rows = [
      for (final (at, QuestionOption(:label, :description)) in options.indexed)
        _Option(
          key: ValueKey(label),
          value: label,
          description: inFull(description),
          isRecommended: label == recommended,
          isOn: filled.chosen.contains(label),
          isOneOfMany: multiple,
          lock: lock,
          focusNode: at == 0 ? first : null,
          onToggle: () => _toggle(label),
        ),
    ];
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: '${inFull(header)} ${inFull(prompt)}'.trim(),
      hint: [...hints, if (isMissing) t.request.mustAnswer].join('. '),
      child: Padding(
        padding: const EdgeInsets.only(top: 4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 8,
          children: [
            ExcludeSemantics(
              child: Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (header.isNotEmpty) Said(inFull(header), style: small),
                    Said(inFull(prompt), style: TextStyles.strong),
                  ],
                ),
              ),
            ),
            if (hints.isNotEmpty) ExcludeSemantics(child: Text(hints.join('. '), style: small)),
            if (multiple)
              ...rows
            else if (rows.isNotEmpty)
              // The question's own name is around it.
              Radios<String>(
                label: '',
                value: filled.chosen.firstOrNull,
                onPick: (label) {
                  if (lock.takes()) _toggle(label);
                },
                child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 8, children: rows),
              ),
            if (!multiple && !required_ && filled.chosen.isNotEmpty)
              Align(
                alignment: Alignment.centerLeft,
                child: LockGate(
                  lock: lock,
                  child: WordsLink(
                    t.request.clear,
                    style: TextStyles.note,
                    onBegan: lock.began,
                    onPress: () {
                      if (lock.takes()) onChanged(FilledQuestion(ownWords: filled.ownWords));
                    },
                  ),
                ),
              ),
            if (ownWords)
              OwnWords(
                text: filled.ownWords,
                label: t.request.ownWordsLabel(inFull(prompt)),
                placeholder: t.request.ownWords,
                focusNode: options.isEmpty ? first : null,
                onChanged: (words) => onChanged(FilledQuestion(chosen: filled.chosen, ownWords: words)),
              ),
            if (isMissing)
              Semantics(
                container: true,
                liveRegion: true,
                child: Text(
                  t.request.mustAnswer,
                  style: TextStyles.note.copyWith(color: context.fold.color.stoppedTalk),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// An option of a question, with its box, or with its circle in the [Radios] of its question.
class _Option extends StatelessWidget {
  const _Option({
    required this.value,
    required this.description,
    required this.isRecommended,
    required this.isOn,
    required this.isOneOfMany,
    required this.lock,
    required this.onToggle,
    this.focusNode,
    super.key,
  });

  /// Its label as the bot wrote it, by which it is chosen.
  final String value;
  final String description;
  final bool isRecommended;
  final bool isOn;
  final bool isOneOfMany;
  final LetterLock lock;

  /// Of a box. A circle is chosen by its [Radios].
  final VoidCallback onToggle;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final spoken = [
      inFull(value),
      if (isRecommended) t.request.recommended,
      if (description.isNotEmpty) description,
    ].join(', ');
    return LockGate(
      lock: lock,
      child: isOneOfMany
          ? CheckPress(
              checked: isOn,
              label: spoken,
              onBegan: lock.began,
              focusNode: focusNode,
              radius: AnswerFace.radius,
              onToggle: (_) {
                if (lock.takes()) onToggle();
              },
              child: _face(context),
            )
          : RadioPress<String>(
              value: value,
              label: spoken,
              onBegan: lock.began,
              focusNode: focusNode,
              radius: AnswerFace.radius,
              builder: (context, {required chosen}) => _face(context),
            ),
    );
  }

  Widget _face(BuildContext context) {
    final talk = context.talk;
    final quiet = TextStyles.note.copyWith(color: isOn ? talk.answerText : talk.support);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: isOn ? talk.answer : talk.background,
        borderRadius: AnswerFace.radius,
        border: Border.all(color: isOn ? talk.strong : talk.border, width: isOn ? 2 : Sizes.border),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.answer),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
          child: Row(
            spacing: 12,
            children: [
              CustomPaint(
                size: const Size.square(20),
                painter: _MarkPainter(
                  isOn: isOn,
                  isBox: isOneOfMany,
                  color: isOn ? talk.strong : talk.support,
                  ink: talk.strongText,
                ),
              ),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Said(inFull(value), style: TextStyles.body.copyWith(color: isOn ? talk.answerText : null)),
                    if (isRecommended) Text(t.request.recommended, style: quiet),
                    if (description.isNotEmpty) Said(description, style: quiet),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _MarkPainter extends CustomPainter {
  const _MarkPainter({required this.isOn, required this.isBox, required this.color, required this.ink});
  final bool isOn;
  final bool isBox;
  final Color color;
  final Color ink;

  @override
  void paint(Canvas canvas, Size size) {
    final fill = Paint()..color = color;
    final line = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5;
    final around = (Offset.zero & size).deflate(1.25);
    if (!isBox) {
      canvas.drawOval(around, line);
      if (isOn) canvas.drawCircle(size.center(Offset.zero), 5, fill);
      return;
    }
    final box = RRect.fromRectAndRadius(around, const Radius.circular(4));
    if (!isOn) return canvas.drawRRect(box, line);
    canvas
      ..drawRRect(box, fill)
      ..drawPath(
        Path()
          ..moveTo(5.5, 10.2)
          ..lineTo(8.8, 13.4)
          ..lineTo(14.6, 6.8),
        Paint()
          ..color = ink
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2,
      );
  }

  @override
  bool shouldRepaint(_MarkPainter old) => old.isOn != isOn || old.isBox != isBox || old.color != color;
}
