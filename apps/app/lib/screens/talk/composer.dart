import 'dart:async';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../platform/pictures_native.dart'
    if (dart.library.js_interop) '../../platform/pictures_web.dart'
    as pictures;
import '../../store/answerers.dart';
import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/answer.dart';
import '../../ui/glass.dart';
import '../../ui/haptics.dart';
import '../../ui/icon.dart';
import '../../ui/keyboard.dart';
import '../../ui/moved.dart';
import '../../ui/press.dart';
import '../../ui/reactions.dart';
import '../../ui/shared_width.dart';
import '../../ui/shown_picture.dart';
import '../../words/channel_editor_pt_br.dart';
import '../../words/words.dart';
import 'draft.dart';
import 'facts.dart';
import 'lock.dart';
import 'memory.dart';
import 'open_talk.dart';
import 'talk_motion.dart';
import 'who_answers.dart';
import 'words_field.dart';

/// The owner stops typing, for the bot's faces, after this long with no keystroke.
const typingQuiet = Duration(milliseconds: 3000);

/// A window this short, or a zoomed one, has little room for what is around a request.
const _shortWindow = 420.0;

bool isShort(BuildContext context) => MediaQuery.heightOf(context) <= _shortWindow;

typedef _Facts = ({String name, Destination to, String? gone, bool besideRequest, bool photos, Answering? who});

/// The field, and over it where its text goes. What the owner types plays on the bots' faces: the package says what it
/// means.
class Composer extends StatefulWidget {
  const Composer({required this.talk, super.key});
  final OpenTalk talk;

  @override
  State<Composer> createState() => ComposerState();
}

class ComposerState extends State<Composer> {
  List<Photo> get _photos => _talk.photos;

  /// Pictures are being read or sent: the text may still be written, and nothing is sent.
  bool _busy = false;
  late final VoidCallback _unlisten;
  PictureWords get _p => t.conversation.picture;

  /// The most pictures of a message: the contract's bound.
  static const _photosMax = 8;

  bool get _takesPhotos => _talk.draft.to is ToTalk && offers(_talk.state, AbilityKnown.attachments);

  Future<void> _pick([Future<List<Uint8List>> Function()? read]) async {
    if (!mounted || _busy || !_takesPhotos) return;
    if (_photos.length >= _photosMax) {
      setState(() => _note = _p.limit);
      return;
    }
    final talk = _talk;
    // Not before the owner chose: a browser may never say that they chose none, and the text can go meanwhile.
    void reads() {
      if (!mounted) return;
      setState(() {
        _busy = true;
        _note = _p.preparing;
      });
    }

    try {
      if (read != null) reads();
      final selected =
          await (read?.call() ?? pictures.choose(_photosMax - _photos.length, [_p.photos, _p.files, _p.cancel], reads));
      if (!mounted || talk != _talk) return;
      if (talk.memory.photosWaiting + selected.length > TalkMemory.photosMost) {
        _note = _p.waiting;
        return;
      }
      if (selected.length + _photos.length > _photosMax) {
        _note = _p.limit;
        return;
      }
      if (selected.any((bytes) => bytes.isEmpty || bytes.length > uploadBytesMax)) throw const FormatException();
      if (selected.isNotEmpty) talk.draft.point(const ToTalk());
      _photos.addAll(selected.map(Photo.new));
      _note = '';
    } on Object {
      if (mounted) _note = _p.cannotAdd;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _upload() async {
    final talk = _talk;
    final text = talk.draft.text;
    final who = _who(talk.state);
    setState(() => _busy = true);
    final sent = <AttachmentRef>[];
    try {
      for (final (i, image) in _photos.indexed) {
        setState(() => _note = '${_p.uploading} ${i + 1}/${_photos.length}…');
        sent.add(image.sent ??= await talk.client.upload(image.bytes));
        if (!mounted || talk != _talk) return;
      }
      if (text != talk.draft.text || talk.draft.to is! ToTalk || who != _who(talk.state)) {
        _note = _p.changed;
        return;
      }
      _send((text) => _post(text, sent));
    } on Object {
      if (mounted) _note = _p.uploadFailed;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  OpenTalk get _talk => widget.talk;
  late final _reactions = BotReactions.of(context);
  late final _answerers = Answerers.of(context);
  late final _shown = ClientScope.of(context);
  final _line = GlobalKey<WhoAnswersState>();

  /// Why the text did not go, or in how many parts it did.
  String _note = '';

  /// The request the owner tried to send the text to, when it was gone. Only then is a button there that sends it as a
  /// message.
  BotRequestId? _tried;
  ComposerMemory _memory = emptyComposer;

  /// The bots whose faces see the owner typing.
  List<BotId> _watching = const [];
  Timer? _quiet;

  @override
  void initState() {
    super.initState();
    _unlisten = pictures.listen((read) {
      unawaited(_pick(read));
    }, () => mounted && _talk.field.hasFocus);
    _talk.field.addListener(_focused);
    _shown.addListener(_remember);
    _talk.choose = _choose;
    // Not while the page is built: a choice that goes is told to who shows it.
    scheduleMicrotask(() {
      if (mounted) _remember();
    });
  }

  /// Messages go out from here alone. `TalkWatch` could do it too, but then the web's first load has all of [Answerers].
  void _remember() => _answerers.look(_shown.state);

  @override
  void dispose() {
    _unlisten();
    _talk.field.removeListener(_focused);
    _shown.removeListener(_remember);
    if (_talk.choose == _choose) _talk.choose = null;
    _quiet?.cancel();
    // The faces are drawn again, which they cannot be while this goes.
    scheduleMicrotask(_stopTyping);
    super.dispose();
  }

  bool _had = false;
  void _focused() {
    final has = _talk.field.hasFocus;
    if (has == _had) return;
    _had = has;
    if (has) {
      _talk.draft.enter();
    } else {
      _stopTyping();
      _talk.draft.leave();
    }
  }

  Answering? _who(ClientState state) => _answerers.among(state, talkIn(state, _talk.channelId));
  List<BotId> get _bots => _who(_talk.state)?.to ?? talkIn(_talk.state, _talk.channelId)?.botIds ?? const [];

  void _choose(List<BotId> bots) {
    _stopTyping();
    _talk.log.makeRoom();
    _talk.motion.types();
    setState(() => _note = '');
    final wasInLine = _line.currentState?.hasFocus ?? false;
    _answerers.choose(_talk.channelId, bots);
    // The line goes when one bot is left and nobody is chosen.
    if (wasInLine && _who(_talk.state) == null) _talk.field.requestFocus();
  }

  Sent _post(String text, [List<AttachmentRef> pictures = const []]) {
    final shown = _who(_talk.state);
    _answerers.catchUp();
    final who = _who(_talk.state);
    if (who?.isLost ?? false) return Held(channelEditorWords.who.notSent);
    // The owner has not seen yet who would get it.
    if (who != shown) return Held(channelEditorWords.who.changedElsewhere);
    final sent = _talk.post(text, to: who?.to, attachments: pictures);
    if (sent is Went) {
      _photos.clear();
      _line.currentState?.close();
    }
    return sent;
  }

  void _stopTyping() {
    _quiet?.cancel();
    for (final bot in _watching) {
      _reactions.hold(bot, FoldieModifier.typing, on: false);
    }
    _watching = const [];
  }

  void _typed() {
    if (_watching.isEmpty) {
      _watching = _bots;
      for (final bot in _watching) {
        _reactions.hold(bot, FoldieModifier.typing, on: true);
      }
    }
    _quiet?.cancel();
    _quiet = Timer(typingQuiet, _stopTyping);
  }

  void _play(FoldieReaction reaction) {
    for (final bot in _bots) {
      _reactions.play(bot, reaction);
    }
  }

  final _words = GlobalKey<WordsFieldState>();

  /// A letter typed with the conversation in focus.
  void type(String character) => _words.currentState?.type(character);

  void edit(String next) {
    // No keystroke brings this many: it was pasted.
    final added = next.length - _talk.draft.text.length;
    if (added > 0 && isLongPaste(next.substring(next.length - added))) _play(FoldieReaction.pastedLong);
    final (:reactions, :memory) = composerEdit(_memory, next);
    _memory = memory;
    reactions.forEach(_play);
    setState(() {
      _note = '';
      _tried = null;
    });
    _talk.log.makeRoom();
    _talk.motion.types();
    _talk.draft.write(next);
    next.isEmpty ? _stopTyping() : _typed();
  }

  void _send(Sent Function(String text) send) {
    final draft = _talk.draft;
    if (isBlank(draft.text) && (_photos.isEmpty || draft.to is! ToTalk)) return;
    _talk.log.makeRoom();
    // The face takes the message when the service accepts it: see `reactionsBetween`.
    final sent = send(draft.text.trim());
    switch (sent) {
      case Held(:final why):
        setState(() => _note = why);
      case Went(:final parts):
        tapBack(context);
        setState(() {
          _note = parts > 1 ? t.conversation.split(parts) : '';
          _tried = null;
        });
        _memory = emptyComposer;
        _talk.motion.types();
        draft.sent();
        _stopTyping();
    }
  }

  void _submit() {
    if (_busy) return;
    if (_photos.isNotEmpty && _talk.draft.to is ToTalk) {
      unawaited(_upload());
      return;
    }
    switch (_talk.draft.to) {
      case ToTalk():
        _send(_post);
      case final AnswerTo to:
        if (_goneFor(_talk.state, to) == null) return _send((text) => _talk.answer(text, to));
        _talk.log.makeRoom();
        setState(() => _tried = to.requestId);
    }
  }

  String? _goneFor(ClientState state, Destination to) =>
      to is AnswerTo ? whyGone(state, _talk.ended(state), _talk.channelId, to) : null;

  _Facts _facts(ClientState state) {
    final to = _talk.draft.to;
    final channel = talkIn(state, _talk.channelId);
    final bot = channel == null ? null : directBot(state, channel);
    final gone = _goneFor(state, to);
    return (
      name: bot != null ? calledBy(bot) : (channel == null ? '' : channelName(state, channel)),
      to: to,
      gone: gone,
      besideRequest: requestsIn(state, _talk.channelId).any((request) => isOpenIn(state, request.requestId)),
      photos: _takesPhotos,
      // An answer goes to the bot that asked. With the question gone, the text can only go as a message.
      who: to is AnswerTo && gone == null ? null : _who(state),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_talk.draft, _answerers]),
    // All of it belongs to the field: who sends goes on writing.
    builder: (context, _) => FieldGround(
      child: Select(
        _facts,
        builder: (context, facts, _) => AnswererGround(
          who: facts.who,
          child: Builder(builder: (context) => _look(context, facts)),
        ),
      ),
    ),
  );

  Widget _look(BuildContext context, _Facts facts) {
    final talk = context.talk;
    final short = isShort(context);
    final draft = _talk.draft;
    final (:name, :to, :gone, :besideRequest, :photos, :who) = facts;
    final pointed = to is AnswerTo ? to : null;
    final blank = isBlank(draft.text) && (_photos.isEmpty || pointed != null);
    final lost = gone != null && !blank;
    // In the field and not over it: a text that starts takes no room from the letters.
    final goesAs = pointed == null && besideRequest && draft.isSettled;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: short ? 4 : 8,
      children: [
        if (pointed == null && _photos.isNotEmpty)
          SizedBox(
            height: 70,
            child: ListView.separated(
              scrollDirection: Axis.horizontal,
              itemCount: _photos.length,
              separatorBuilder: (_, _) => const SizedBox(width: 8),
              itemBuilder: (context, i) {
                final photo = _photos[i];
                return Press(
                  label: '${_p.remove} ${i + 1}',
                  onPress: () {
                    if (!_busy) {
                      setState(() {
                        _photos.remove(photo);
                        _note = '';
                      });
                    }
                  },
                  child: Stack(
                    children: [
                      ClipRRect(
                        borderRadius: BorderRadius.circular(12),
                        child: SizedBox(
                          width: 78,
                          height: 70,
                          child: Pixels(photo.bytes, side: 240, fit: BoxFit.cover, key: ObjectKey(photo)),
                        ),
                      ),
                      Positioned(
                        right: 2,
                        top: 2,
                        child: DecoratedBox(
                          decoration: BoxDecoration(shape: BoxShape.circle, color: talk.background),
                          child: Padding(
                            padding: const EdgeInsets.all(4),
                            child: PicIcon(Pic.close, size: 16, color: talk.strong),
                          ),
                        ),
                      ),
                    ],
                  ),
                );
              },
            ),
          ),
        if (_note.isNotEmpty) ComposerNote(_note),
        if (pointed != null)
          _GoingTo(
            to: pointed,
            gone: gone == null ? null : (lost ? t.conversation.answerGone(gone) : '$gone.'),
            lock: _talk.lock,
            onMessage: () {
              _talk.log.makeRoom();
              draft.point(const ToTalk());
              _talk.field.requestFocus();
            },
            onSendAsMessage: lost && _tried == pointed.requestId
                ? () {
                    if (_photos.isEmpty) {
                      _send(_post);
                    } else {
                      draft.point(const ToTalk());
                    }
                    _talk.field.requestFocus();
                  }
                : null,
          ),
        ListenableBuilder(
          listenable: _talk.field,
          builder: (context, child) {
            final focused = _talk.field.hasFocus;
            return Drawing(
              key: _talk.motion.field,
              listens: _talk.motion.ofFields,
              as: _talk.motion.ofField,
              child: Glass(
                radius: const BorderRadius.all(Radius.circular(Sizes.fieldRadius)),
                strength: Glass.field,
                edge: focused ? talk.strong : null,
                halo: focused ? talk.strong.withValues(alpha: 0.12) : null,
                child: _under(who, child!),
              ),
            );
          },
          child: Padding(
            padding: EdgeInsets.fromLTRB(photos ? _rim : 18, _rim, _rim, _rim),
            child: Row(
              // The button stays beside the last line.
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                if (photos)
                  Press(
                    label: _p.add,
                    onPress: () => unawaited(_pick()),
                    child: SizedBox.square(
                      dimension: Sizes.touch,
                      child: Center(child: PicIcon(Pic.plus, size: 22, color: talk.strong)),
                    ),
                  ),
                Expanded(
                  child: ConstrainedBox(
                    constraints: BoxConstraints(minHeight: Sizes.touch, maxHeight: _most(context)),
                    child: Center(
                      heightFactor: 1,
                      child: Padding(
                        padding: EdgeInsets.symmetric(vertical: goesAs ? 2.5 : 11),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            if (goesAs)
                              Semantics(
                                container: true,
                                liveRegion: true,
                                label: '${t.conversation.goesAsMessage} ${t.conversation.notAnAnswer}',
                                excludeSemantics: true,
                                child: Text(
                                  t.conversation.goesAsMessage,
                                  style: TextStyles.note.copyWith(color: talk.support),
                                ),
                              ),
                            Flexible(
                              child: WordsField(
                                key: _words,
                                text: draft.text,
                                label: pointed == null
                                    ? t.conversation.placeholder(writesTo(who, aloud: true) ?? name)
                                    : t.conversation.answerTo(pointed.question),
                                placeholder: pointed == null
                                    ? t.conversation.placeholder(writesTo(who) ?? isolate(name))
                                    : t.conversation.orInWords,
                                focusNode: _talk.field,
                                style: TextStyles.field,
                                onChanged: edit,
                                onSubmit: _submit,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 6),
                _SendButton(isOff: blank || _busy, motion: _talk.motion, onPress: _submit),
              ],
            ),
          ),
        ),
      ],
    );
  }

  /// The words of the field, under who answers them.
  Widget _under(Answering? who, Widget words) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (who != null) WhoAnswers(key: _line, who: who, onChoose: _choose),
      words,
    ],
  );

  /// Between the edge of the field and the room of the button in it.
  static const _rim = (Sizes.field - Sizes.touch) / 2;

  /// It grows with its text up to here, and then the text scrolls inside: four lines, or less in a window with little room.
  double _most(BuildContext context) => max(
    Sizes.touch,
    min(MediaQuery.textScalerOf(context).scale(110), MediaQuery.heightOf(context) * (isShort(context) ? 0.2 : 0.35)),
  );
}

class _SendButton extends StatelessWidget {
  const _SendButton({required this.isOff, required this.motion, required this.onPress});
  final bool isOff;
  final TalkMotion motion;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final face = SizedBox.square(
      dimension: Sizes.touch,
      child: Center(
        child: DecoratedBox(
          decoration: BoxDecoration(shape: BoxShape.circle, color: talk.send),
          child: SizedBox.square(
            dimension: Sizes.send,
            child: Center(
              child: Drawing(
                listens: motion.goes,
                as: motion.ofArrow,
                child: PicIcon(Pic.arrowUp, size: 21, stroke: 2.1, color: talk.sendText),
              ),
            ),
          ),
        ),
      ),
    );
    if (isOff) return DisabledAnswer(label: t.conversation.send, child: face);
    return Press(
      label: t.conversation.send,
      onPress: onPress,
      radius: const BorderRadius.all(Radius.circular(Sizes.touch / 2)),
      child: face,
    );
  }
}

/// What the app says over the field, on a sheet that scrolls when it is long.
class ComposerNote extends StatelessWidget {
  const ComposerNote(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: true,
    child: DecoratedBox(
      decoration: BoxDecoration(
        color: context.talk.balloon,
        borderRadius: AnswerFace.radius,
        border: Border.all(color: context.talk.border),
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: MediaQuery.heightOf(context) * 0.3),
        child: SingleChildScrollView(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
          child: Text(text, style: TextStyles.hint),
        ),
      ),
    ),
  );
}

/// Where the text of the field goes, when it goes to a request, and the ways to a message.
class _GoingTo extends StatelessWidget {
  const _GoingTo({
    required this.to,
    required this.gone,
    required this.lock,
    required this.onMessage,
    required this.onSendAsMessage,
  });
  final AnswerTo to;
  final String? gone;
  final LetterLock lock;
  final VoidCallback onMessage;

  /// Set once the owner tried to send a text that can answer nothing.
  final VoidCallback? onSendAsMessage;

  @override
  Widget build(BuildContext context) {
    final short = isShort(context);
    final color = context.fold.color;
    final hint = TextStyles.hint.copyWith(color: context.talk.support);
    final says = Semantics(
      container: true,
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          // Its start is enough to know it by. All of it is in the letter, and in the field's name.
          Text.rich(
            TextSpan(
              text: '${t.conversation.answering(to.bot)} ',
              children: [
                TextSpan(
                  text: isolate(to.question),
                  style: TextStyle(color: color.text),
                ),
              ],
            ),
            maxLines: short ? 1 : 2,
            overflow: TextOverflow.ellipsis,
            style: hint,
          ),
          if (gone case final gone?) Text(gone, style: hint.copyWith(color: color.stoppedTalk)),
          if (onSendAsMessage != null) Text(t.conversation.nothingSent, style: hint),
        ],
      ),
    );
    Widget way(String text, VoidCallback onPress) => LockGate(
      lock: lock,
      child: LetterPress(
        lock: lock,
        onPress: onPress,
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: short ? 24 : 32),
          child: Align(
            widthFactor: 1,
            heightFactor: 1,
            child: Text(text, style: hint.copyWith(decoration: TextDecoration.underline)),
          ),
        ),
      ),
    );
    // Ten letters of the text have room beside the ways, or these go under it.
    final least = MediaQuery.textScalerOf(context).scale(16) * (short ? 4 : 10);
    return Padding(
      padding: short ? EdgeInsets.zero : const EdgeInsets.only(left: 18, right: 6),
      child: SharedWidth(
        gap: 12,
        lineGap: 0,
        children: [
          Share(
            from: least,
            child: Align(alignment: Alignment.bottomLeft, child: says),
          ),
          // Its words alone beside the text, and the whole of a line of its own.
          Share(
            of: 0.001,
            child: Align(
              alignment: Alignment.bottomRight,
              // The first is at the end of the last line, and stays there when another comes beside it or over it.
              child: Wrap(
                alignment: WrapAlignment.end,
                spacing: 12,
                children: [
                  if (onSendAsMessage case final send?) way(t.conversation.sendAsMessage, send),
                  way(t.conversation.writeMessage, onMessage),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
