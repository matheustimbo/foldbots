import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show TextInputAction;
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/display.dart';
import '../../store/memory.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../ui/channel_faces.dart';
import '../../ui/icon.dart';
import '../../ui/keyboard.dart';
import '../../ui/line_field.dart';
import '../../ui/menu.dart';
import '../../ui/menu_row.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/part_name.dart';
import '../../ui/pill.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../ui/toast.dart';
import '../../words/routines_pt_br.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import '../channel/in_view.dart';
import '../new_bot/controls.dart' show SmallButton;
import '../talk/words_field.dart';
import '../tasks/state_box.dart';
import 'routine_draft.dart';
import 'routine_facts.dart';
import 'routine_leaving.dart';

/// The most letters of a name, and of what to do.
const _nameMax = 40;
const _textMax = 4000;

typedef _Place = ({ChannelId id, String name, List<BotId> bots});

/// What the form reads in the state.
typedef _View = ({
  Routine? routine,
  bool isRead,
  bool isLive,
  List<Bot> bots,
  List<_Place> places,
  ZoneName? zone,
  int? ahead,
  RoutineAct? act,
});

/// What is filled in of a routine: what to do, who does it, when, and where the result is told.
class RoutineForm extends StatefulWidget {
  const RoutineForm(this.routineId, {this.of, super.key});

  /// Null: a new one.
  final RoutineId? routineId;

  /// Whose routines the list has. A new one begins with that bot.
  final BotId? of;

  @override
  State<RoutineForm> createState() => _RoutineFormState();
}

class _RoutineFormState extends State<RoutineForm> {
  late final Shown _shown = ClientScope.of(context);
  late final AppRouter _router = RouterScope.of(context);
  late final RoutineDrafts _drafts = PageMemory.of(context).one(RoutineDrafts.new);
  late final UnsavedPage _unsaved = UnsavedPage.of(context);
  late final ThisDevice _device = context.getInheritedWidgetOfExactType<DeviceScope>()!.device;

  final _text = FocusNode(debugLabel: 'what the routine does');
  final _name = FocusNode(debugLabel: 'the name of the routine');
  final _clock = FocusNode(debugLabel: 'the hour of the routine');
  final _bot = FocusNode(debugLabel: 'the bot of the routine');
  final _zone = FocusNode(debugLabel: 'the zone of the routine');
  final _ground = FocusNode(debugLabel: 'the page of the routine', skipTraversal: true);
  final _parts = {for (final field in RoutineField.values) field: GlobalKey()};
  final _conflict = GlobalKey();

  /// What misses, once the owner tried to save it.
  RoutineField? _wrong;

  /// The list of the bots is open, though one is chosen.
  bool _picks = false;
  bool _holds = false;

  /// The owner saved while the service still does something else to the routine: it is saved after that.
  bool _waits = false;

  RoutineId? get _id => widget.routineId;
  RoutineDraft? get _draft => _drafts.open[_id];

  @override
  void initState() {
    super.initState();
    _open();
    _shown.addListener(_heard);
    _unsaved.page = _guard;
  }

  @override
  void didUpdateWidget(RoutineForm old) {
    super.didUpdateWidget(old);
    if (old.routineId == widget.routineId && old.of == widget.of) return;
    _waits = false;
    _open();
  }

  @override
  void dispose() {
    _shown.removeListener(_heard);
    if (identical(_unsaved.page, _guard)) _unsaved.page = null;
    if (_holds) _device.holdLeaving(false);
    for (final node in [_text, _name, _clock, _bot, _zone, _ground]) {
      node.dispose();
    }
    super.dispose();
  }

  late final _guard = (
    loses: (AppRoute? to) => to != _router.value && _drafts.isChanged(_id) && _command == null,
    asks: (VoidCallback go, VoidCallback onStay) => RoutineLeaving(
      isNew: _id == null,
      onStay: onStay,
      onLeave: () {
        _drafts.drop(_id);
        go();
      },
    ),
  );

  /// What the service was asked to save and did not answer yet.
  Command? get _command => _writing(_shown.state);

  Command? _writing(ClientState state) => switch (_actIn(state)) {
    RoutineAct(:final command, :final status) when command is CreateRoutine || command is ChangeRoutine =>
      isInAir(status) || status is Accepted ? command : null,
    _ => null,
  };

  /// The last thing asked of this one. One that was removed is made anew.
  RoutineAct? _actIn(ClientState state) =>
      state.routines.acts[_id] ?? (_isGoneIn(state) ? state.routines.acts[null] : null);

  bool _isGoneIn(ClientState state) => _id != null && state.routines.list.isRead && state.routines[_id!] == null;

  bool get _isHere => switch (_router.value) {
    NewRoutineRoute(:final of) => _id == null && of == widget.of,
    EditRoutineRoute(:final routineId) => routineId == _id,
    _ => false,
  };

  /// One that the owner left as it was begins anew. It is not dropped as they leave: the page that goes away still shows it.
  void _open() {
    if (_command == null && !_drafts.isChanged(_id)) _drafts.drop(_id);
    _begin();
  }

  void _heard() {
    // One that goes away must not begin again what the next one begins.
    if (!_isHere) return;
    _begin();
    if (!_waits || _isTaken(_shown.state)) return;
    final isGone = _isGoneIn(_shown.state);
    setState(() => _waits = false);
    // The state is on its way to whoever listens. One that was removed is made anew only when the owner says so.
    if (!isGone) {
      scheduleMicrotask(() {
        if (mounted && _isHere) _save();
      });
    }
  }

  /// The service does something else to it, and takes no other command meanwhile.
  bool _isTaken(ClientState state) => isInAir(state.routines.acts[_isGoneIn(state) ? null : _id]?.status);

  /// The form opens on the routine as it is, and follows it for as long as the owner writes nothing.
  void _begin() {
    final state = _shown.state;
    final id = _id;
    if (id == null) {
      if (_drafts.began[null] != null) return;
      final of = widget.of;
      final blank = RoutineDraft(botId: of != null && botById(state, of) != null ? of : null);
      final draft = _drafts.open[null] ??= blank;
      _drafts.began[null] = (draft: draft, revision: 0);
      return;
    }
    final routine = state.routines[id];
    final began = _drafts.began[id];
    if (routine == null || _writing(state) != null) return;
    final isChanged = _drafts.isChanged(id);
    // What another device wrote is for the owner to choose.
    if (isChanged && began?.revision != routine.revision) return;
    final draft = RoutineDraft.of(state, routine);
    if (draft == null || draft == began?.draft && began?.revision == routine.revision) return;
    // Its place may be lost with no new writing of it.
    _drafts.open[id] = isChanged && began != null
        ? _drafts.open[id]!.over(draft, began: began.draft).placedIn(state)
        : draft;
    _drafts.began[id] = (draft: draft, revision: routine.revision);
    if (began != null && mounted) setState(() {});
  }

  void _write(RoutineDraft draft) {
    if (_command != null || _waits) return;
    setState(() {
      _drafts.open[_id] = draft;
      if (_wrong != draft.missing) _wrong = null;
    });
    final holds = _drafts.isChanged(_id);
    if (holds != _holds) _device.holdLeaving(_holds = holds);
  }

  void _choose(Bot bot) {
    _write(_draft!.by(bot.botId));
    setState(() => _picks = false);
    // The list goes, and must not take the focus with it.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _bot.requestFocus();
    });
  }

  bool _isConflict(Routine? routine) {
    final began = _drafts.began[_id];
    return routine != null && began != null && began.revision != routine.revision && _drafts.isChanged(_id);
  }

  void _save() {
    final state = _shown.state;
    // A channel may have gone while its row was chosen.
    final draft = _draft?.placedIn(state);
    if (draft == null || _command != null || _waits) return;
    _drafts.open[_id] = draft;
    final id = _id;
    final routine = id == null ? null : state.routines[id];
    if (_isConflict(routine)) {
      if (_conflict.currentContext case final context?) bringIntoView(context, margin: const EdgeInsets.all(12));
      Toaster.of(context).say(RoutineDraft.of(state, routine!) == null ? routineWords.cannotEdit : routineWords.choose);
      return;
    }
    if (draft.missing case final missing?) {
      setState(() => _wrong = missing);
      switch (missing) {
        case RoutineField.text:
          _text.requestFocus();
        case RoutineField.clock:
          _clock.requestFocus();
        case RoutineField.name:
          _name.requestFocus();
        case RoutineField.bot || RoutineField.days || RoutineField.place:
          break;
      }
      if (_parts[missing]!.currentContext case final context?) {
        bringIntoView(context, margin: const EdgeInsets.symmetric(vertical: 24));
      }
      return;
    }
    if (routine != null && !_drafts.isChanged(id)) return _router.up();
    final plan = draft.planIn(state);
    if (plan == null) return Toaster.of(context).say(t.app.reconnecting);
    FocusManager.instance.primaryFocus?.unfocus();
    if (_isTaken(state)) return setState(() => _waits = true);
    if (routine == null) {
      _shown.client.createRoutine(plan);
    } else {
      _shown.client.changeRoutine(id!, _drafts.began[id]!.revision, plan);
    }
  }

  void _keepMine(Routine routine) {
    final state = _shown.state;
    final theirs = RoutineDraft.of(state, routine);
    if (theirs == null) return;
    setState(() {
      _drafts.open[_id] = _draft!.over(theirs, began: _drafts.began[_id]!.draft).placedIn(state);
      _drafts.began[_id] = (draft: theirs, revision: routine.revision);
    });
    Toaster.of(context).say(routineWords.restIsTheirs);
    _chose();
  }

  void _useTheirs(Routine routine) {
    final draft = RoutineDraft.of(_shown.state, routine);
    if (draft == null) return;
    setState(() {
      _drafts.open[_id] = draft;
      _drafts.began[_id] = (draft: draft, revision: routine.revision);
      _wrong = null;
    });
    _chose();
  }

  /// That it was not saved over the other one is settled now.
  void _chose() {
    _shown.client.heardRoutineAct(_id);
    _ground.requestFocus();
  }

  _View _pick(ClientState state) {
    final id = _id;
    final routine = id == null ? null : state.routines[id];
    final zone = _draft?.zone ?? state.routines.zone;
    return (
      routine: routine,
      isRead: state.routines.list.isRead,
      isLive: state.status == ConnectionStatus.live,
      bots: state.bots,
      places: [
        for (final channel in state.channels)
          if (channel.name case final name? when channel.botIds.contains(_draft?.botId))
            (id: channel.channelId, name: name, bots: channel.botIds),
      ],
      zone: state.routines.zone,
      ahead: zone == null ? null : aheadOf(zone, [?routine, ...state.routines.list.routines]),
      act: _actIn(state),
    );
  }

  static bool _same(_View a, _View b) =>
      identical(a.routine, b.routine) &&
      a.isRead == b.isRead &&
      a.isLive == b.isLive &&
      listEquals(a.bots, b.bots) &&
      a.places.length == b.places.length &&
      a.places.indexed.every((each) {
        final (one, other) = (each.$2, b.places[each.$1]);
        return one.id == other.id && one.name == other.name && listEquals(one.bots, other.bots);
      }) &&
      a.zone == b.zone &&
      a.ahead == b.ahead &&
      identical(a.act, b.act);

  @override
  Widget build(BuildContext context) => Select(_pick, same: _same, builder: (context, view, _) => _page(context, view));

  Widget _page(BuildContext context, _View view) {
    const w = routineWords;
    final draft = _draft;
    final isNew = _id == null;
    final isBusy = _command != null || _waits;
    final bot = view.bots.where((bot) => bot.botId == draft?.botId).firstOrNull;
    final canSave = draft != null && (view.bots.isNotEmpty);
    final makes = isNew || view.isRead && view.routine == null;
    final page = PageFrame(
      title: isNew ? w.create : w.editTitle,
      under: isBusy ? (makes ? w.making : w.saving) : null,
      back: isNew ? w.back : t.newBot.back,
      onBack: _router.up,
      scrollFocus: _ground,
      foot: !canSave
          ? null
          : MainButton(
              isBusy
                  ? (makes ? w.making : w.saving)
                  : view.act?.status is Failed && view.act?.command is! RemoveRoutine
                  ? w.again
                  : makes
                  ? w.make
                  : w.save,
              busy: isBusy,
              onPress: _save,
            ),
      child: draft == null
          ? _nothing(context, view)
          : view.bots.isEmpty
          ? _note(context, w.noBots)
          : IgnorePointer(ignoring: isBusy, child: _fields(context, view, draft, bot)),
    );
    return bot == null ? page : TalkGround(paint: paintOf(bot.look), child: page);
  }

  Widget _note(BuildContext context, String says) => Padding(
    padding: const EdgeInsets.only(top: 44),
    child: Semantics(
      container: true,
      liveRegion: true,
      child: Text(
        says,
        textAlign: TextAlign.center,
        style: TextStyles.body.copyWith(color: context.talk.support),
      ),
    ),
  );

  /// There is nothing to fill in.
  Widget _nothing(BuildContext context, _View view) => _note(
    context,
    view.routine != null
        ? routineWords.cannotEdit
        : view.isRead
        ? '${routineWords.gone}. ${routineWords.goneHint}'
        : routineWords.loading,
  );

  Widget _fields(BuildContext context, _View view, RoutineDraft draft, Bot? bot) {
    const w = routineWords;
    final routine = view.routine;
    final support = context.talk.support;
    final isGone = _id != null && view.isRead && routine == null;
    final failed = switch (view.act) {
      RoutineAct(command: CreateRoutine(), status: Failed(:final reason)) => w.notMade(whyNot(reason)),
      RoutineAct(command: ChangeRoutine(), status: Failed(:final reason)) when !_isConflict(routine) && !isGone =>
        w.notSaved(whyNot(reason)),
      _ => null,
    };
    final after = routine == null
        ? null
        : switch (routine.state) {
            RoutinePause() when lostPlace(routine) => w.goesOn,
            RoutinePause() => w.staysPaused,
            _ => w.fromNext,
          };
    Widget part(RoutineField field, String name, List<Widget> children) => Padding(
      key: _parts[field],
      padding: const EdgeInsets.only(bottom: 17),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 5,
        children: [PartName(name), ...children, ?_troubleOf(field)],
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_isConflict(routine)) _Changed(routine!, key: _conflict, onMine: _keepMine, onTheirs: _useTheirs),
        if (isGone) _Box(says: w.goneSays),
        if (failed != null) _Box(key: ObjectKey(view.act?.commandId), trouble: failed, says: w.kept),
        part(RoutineField.text, w.what, [
          FieldGround(
            child: WashBox(
              child: Padding(
                padding: const EdgeInsets.all(15),
                child: WordsField(
                  text: draft.text,
                  label: w.what,
                  hint: _wrong == RoutineField.text ? w.missingText : w.whatHint,
                  placeholder: w.whatHint,
                  focusNode: _text,
                  max: _textMax,
                  minLines: 3,
                  onChanged: (text) => _write(_draft!.written(text: text)),
                ),
              ),
            ),
          ),
        ]),
        part(RoutineField.bot, w.who, [_bots(context, view.bots, bot)]),
        part(RoutineField.days, w.when, [
          _Days(
            days: draft.days,
            onChanged: (days) => _write(_draft!.written(days: days)),
            clock: LineField(
              key: _parts[RoutineField.clock],
              isEntry: true,
              label: w.hour,
              value: draft.clock,
              focusNode: _clock,
              keyboard: TextInputType.datetime,
              corrects: false,
              max: 5,
              described: w.hourHint,
              wrong: _wrong == RoutineField.clock ? w.missingHour : null,
              onChanged: (clock) => _write(_draft!.written(clock: clock)),
              onEnter: _name.requestFocus,
            ),
          ),
        ]),
        _zoneRow(context, view, draft),
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 9, 4, 13),
          child: Text(w.onceADay, style: TextStyles.hint.copyWith(color: support)),
        ),
        SheetRows(
          children: [
            PlateRow(icon: Pic.strength, name: w.onChange, says: Text(w.onChangeLater), arrow: false, dim: true),
          ],
        ),
        part(RoutineField.place, w.where, [_places(context, view.places, draft, bot)]),
        Padding(
          padding: const EdgeInsets.only(bottom: 17),
          child: Entries(
            children: [
              LineField(
                key: _parts[RoutineField.name],
                isEntry: true,
                label: w.name,
                value: draft.name,
                placeholder: w.nameHint,
                focusNode: _name,
                max: _nameMax,
                near: 30,
                action: TextInputAction.done,
                wrong: _wrong == RoutineField.name ? w.missingName : null,
                onChanged: (name) => _write(_draft!.written(name: name)),
                onEnter: _name.unfocus,
              ),
            ],
          ),
        ),
        if (bot != null && draft.days.isNotEmpty && draft.time != null && !draft.placeLost)
          _Sum(bot, draft, routine: routine, ahead: view.ahead, places: view.places),
        if (after != null)
          Padding(
            padding: const EdgeInsets.only(top: 4),
            child: Text(
              after,
              textAlign: TextAlign.center,
              style: TextStyles.hint.copyWith(color: support),
            ),
          ),
      ],
    );
  }

  /// The fields say themselves what is wrong with them.
  Widget? _troubleOf(RoutineField field) =>
      field == _wrong ? Padding(padding: const EdgeInsets.only(top: 2, left: 4), child: Trouble(field.says)) : null;

  Widget _bots(BuildContext context, List<Bot> bots, Bot? chosen) {
    final support = context.talk.support;
    SheetRow row(
      Bot bot, {
      required VoidCallback onPress,
      required Widget? end,
      FocusNode? focus,
      bool? checked,
      bool? expanded,
    }) => SheetRow(
      key: ValueKey(bot.botId),
      onPress: onPress,
      focusNode: focus,
      checked: checked,
      expanded: expanded,
      faceWidth: 34 + 11,
      face: Avatar.still(bot, size: 34),
      end: end,
      child: RowWords(name: displayName(calledBy(bot)), says: bot.job == null ? null : Said(displayName(bot.name))),
    );
    if (chosen != null && !_picks) {
      return SheetRows(
        under: 0,
        children: [
          row(
            chosen,
            focus: _bot,
            expanded: false,
            onPress: () => setState(() => _picks = true),
            end: PicIcon(Pic.chevronDown, size: 17, color: support),
          ),
        ],
      );
    }
    return SheetRows(
      under: 0,
      children: [
        for (final bot in bots)
          row(
            bot,
            checked: bot.botId == chosen?.botId,
            onPress: () => _choose(bot),
            end: bot.botId == chosen?.botId ? PicIcon(Pic.check, size: 19, color: context.tint) : null,
          ),
      ],
    );
  }

  Widget _zoneRow(BuildContext context, _View view, RoutineDraft draft) {
    const w = routineWords;
    final computers = view.zone;
    final zone = draft.zone ?? computers;
    if (zone == null) return const SizedBox.shrink();
    // The computer's, and the one that the routine has, when that is another.
    final saved = _drafts.began[_id]?.draft.zone;
    final offered = {?computers, ?saved, zone};
    String from(ZoneName of) => of == computers ? w.computers : w.routines;
    final menu = MenuLayer.of(context);
    void open() => menu.open(
      opener: _zone,
      label: w.zone,
      rows: (_) => SheetRows.bare(
        children: [
          for (final each in offered)
            MenuRow(
              icon: each == zone ? Pic.check : Pic.clock,
              name: zoneSays(each),
              says: from(each),
              onPress: () {
                menu.close();
                _write(_draft!.written(zone: each));
              },
            ),
        ],
      ),
    );
    final hasMore = offered.length > 1;
    return SheetRows(
      under: 0,
      children: [
        PlateRow(
          icon: Pic.clock,
          name: w.zone,
          says: Text(zone == computers ? '${zoneSays(zone)} · ${w.computers}' : zoneSays(zone)),
          focusNode: _zone,
          arrow: hasMore,
          onPress: hasMore ? open : null,
        ),
      ],
    );
  }

  Widget _places(BuildContext context, List<_Place> places, RoutineDraft draft, Bot? bot) {
    const w = routineWords;
    Widget? check(bool chosen) => chosen ? PicIcon(Pic.check, size: 19, color: context.tint) : null;
    final isInTalk = !draft.placeLost && draft.channelId == null;
    return SheetRows(
      under: 0,
      children: [
        SheetRow(
          onPress: () => _write(_draft!.tells(null)),
          checked: isInTalk,
          faceWidth: Sizes.rowFace + 11,
          face: const SizedBox(
            width: Sizes.rowFace,
            child: Center(child: RowPic(Pic.bot)),
          ),
          end: check(isInTalk),
          child: RowWords(name: bot == null ? w.theTalk : w.inTalk(isolate(bot.name))),
        ),
        for (final place in places)
          SheetRow(
            key: ValueKey(place.id),
            onPress: () => _write(_draft!.tells(place.id)),
            checked: draft.channelId == place.id,
            faceWidth: Sizes.rowFace + 11,
            face: ChannelFaces(place.bots, around: context.talk.background),
            end: check(draft.channelId == place.id),
            child: RowWords(
              name: isolate(t.channel.named(displayName(place.name))),
              says: Text(t.channel.members(place.bots.length)),
            ),
          ),
      ],
    );
  }
}

/// The days of the week from Monday, two sets of them, and [clock] under those.
class _Days extends StatelessWidget {
  const _Days({required this.days, required this.onChanged, required this.clock});
  final Set<int> days;
  final ValueChanged<Set<int>> onChanged;
  final Widget clock;

  static const _workdays = {1, 2, 3, 4, 5};
  static const _every = {1, 2, 3, 4, 5, 6, 7};

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    return WashBox(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: SheetRow.side),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: Semantics(
                container: true,
                explicitChildNodes: true,
                label: routineWords.weekdays,
                child: Row(
                  spacing: 4,
                  children: [
                    for (var day = 1; day <= 7; day++)
                      Expanded(
                        child: CheckPress(
                          checked: days.contains(day),
                          label: dayName(day),
                          radius: PillFace.radius,
                          color: days.contains(day) ? talk.action : color.plate,
                          onToggle: (on) => onChanged(on ? {...days, day} : ({...days}..remove(day))),
                          child: SizedBox(
                            height: Sizes.touch,
                            child: Center(
                              child: Text(
                                dayLetter(day),
                                style: TextStyles.hintStrong.copyWith(
                                  color: days.contains(day) ? talk.actionText : talk.support,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  for (final (says, set) in [(routineWords.workdays, _workdays), (routineWords.everyDay, _every)])
                    SmallButton(says, selected: setEquals(days, set), onPress: () => onChanged(set)),
                ],
              ),
            ),
            SizedBox(
              height: Sizes.border,
              child: ColoredBox(color: color.divider),
            ),
            clock,
          ],
        ),
      ),
    );
  }
}

/// What the routine will do, as its bot would say it.
class _Sum extends StatelessWidget {
  const _Sum(this.bot, this.draft, {required this.routine, required this.ahead, required this.places});
  final Bot bot;
  final RoutineDraft draft;
  final Routine? routine;
  final int? ahead;
  final List<_Place> places;

  /// The next time by the schedule as it is here. Null: it is not known.
  DateTime? _next(ClientState state, int ahead, DateTime now) {
    final time = draft.time!;
    final zone = draft.zone ?? state.routines.zone;
    final routine = this.routine;
    if (routine?.plan.schedule case final WeeklySchedule plan
        when plan.zone == zone &&
            (plan.hour, plan.minute) == (time.hour, time.minute) &&
            setEquals(daysOf(plan)?.toSet(), draft.days)) {
      // It is the service's to say.
      if (DateTime.tryParse(routine!.nextAt?.value ?? '') case final at?) return at.toLocal();
    }
    final began = routine == null
        ? false
        : beganToday(routine, state.routines.runs[routine.routineId], ahead: ahead, now: now, zone: zone);
    DateTime? at({required bool ranToday}) =>
        nextOf(draft.days, time.hour, time.minute, ahead: ahead, now: now, ranToday: ranToday);
    final next = at(ranToday: began ?? false);
    // Not known whether today is used up: told only when that changes nothing.
    return began == null && next != at(ranToday: true) ? null : next;
  }

  @override
  Widget build(BuildContext context) {
    const w = routineWords;
    final time = draft.time!;
    final when = '${daysSay(draft.days.toList()..sort())} ${atHour(time.hour, time.minute)}';
    final place = places.where((place) => place.id == draft.channelId).firstOrNull;
    final support = context.talk.support;
    return Padding(
      padding: const EdgeInsets.fromLTRB(3, 4, 3, 13),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 13,
        children: [
          Avatar.still(bot, size: 38),
          Expanded(
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: context.fold.color.wash,
                borderRadius: const BorderRadius.only(
                  topLeft: Radius.circular(5),
                  topRight: Radius.circular(18),
                  bottomLeft: Radius.circular(18),
                  bottomRight: Radius.circular(18),
                ),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      w.sum(when, place == null ? null : isolate(t.channel.named(displayName(place.name)))),
                      style: TextStyles.body.copyWith(color: context.fold.color.text),
                    ),
                    // Without a routine of that zone nothing here says what its clock shows, and the next time is not guessed.
                    if (ahead case final ahead? when routine?.state is! RoutinePause || lostPlace(routine!))
                      Now((context, now) {
                        final next = _next(ClientScope.of(context).state, ahead, now);
                        return next == null
                            ? const SizedBox.shrink()
                            : Padding(
                                padding: const EdgeInsets.only(top: 4),
                                child: Text(w.next(nextOn(next, now)), style: TextStyles.hint.copyWith(color: support)),
                              );
                      }),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// Over the fields: what stopped the owner, and what became of what they wrote. It comes into sight.
class _Box extends StatefulWidget {
  const _Box({required this.says, this.trouble, super.key});
  final String? trouble;
  final String says;

  @override
  State<_Box> createState() => _BoxState();
}

class _BoxState extends State<_Box> {
  @override
  void initState() {
    super.initState();
    bringIntoView(context, margin: const EdgeInsets.only(top: 12));
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 13),
    child: WashBox(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: SheetRow.side, vertical: 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 4,
          children: [
            if (widget.trouble case final trouble?) Trouble(trouble),
            Semantics(container: true, liveRegion: true, child: Text(widget.says, style: TextStyles.hint)),
          ],
        ),
      ),
    ),
  );
}

/// Another device changed the routine while the owner wrote: what is there now, and which of the two to go on with.
class _Changed extends StatefulWidget {
  const _Changed(this.routine, {required this.onMine, required this.onTheirs, super.key});
  final Routine routine;
  final ValueChanged<Routine> onMine;
  final ValueChanged<Routine> onTheirs;

  @override
  State<_Changed> createState() => _ChangedState();
}

class _ChangedState extends State<_Changed> {
  @override
  void initState() {
    super.initState();
    bringIntoView(context, margin: const EdgeInsets.only(top: 12));
  }

  @override
  Widget build(BuildContext context) {
    const w = routineWords;
    final plan = widget.routine.plan;
    final color = context.fold.color;
    final support = context.talk.support;
    return Select(
      (state) => (
        bot: writerIn(state, plan.botId)?.name ?? t.conversation.unknownBot,
        channel: channelCalled(state, plan.channelId),
        canUse: RoutineDraft.of(state, widget.routine) != null,
      ),
      builder: (context, now, _) => Padding(
        padding: const EdgeInsets.only(bottom: 17),
        child: WashBox(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(15, 15, 15, 6),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Semantics(
                  container: true,
                  liveRegion: true,
                  child: Text(w.changedHead, style: TextStyles.strong.copyWith(color: color.text)),
                ),
                const SizedBox(height: 4),
                Text(w.changedSays, style: TextStyles.hint.copyWith(color: support)),
                for (final (name, says) in [
                  (w.name, calledRoutine(plan.name)),
                  (w.what, plan.text),
                  (w.who, isolate(now.bot)),
                  (w.when, whenRuns(plan.schedule)),
                  (w.where, now.channel == null ? w.inTalk(isolate(now.bot)) : w.inChannel(now.channel!)),
                ])
                  Padding(
                    padding: const EdgeInsets.only(top: 9),
                    child: MergeSemantics(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(name, style: TextStyles.hint.copyWith(color: support)),
                          Said(
                            says,
                            style: TextStyles.choice.copyWith(color: color.text, fontWeight: FontWeight.w400),
                          ),
                        ],
                      ),
                    ),
                  ),
                const SizedBox(height: 6),
                Wrap(
                  spacing: 18,
                  children: [
                    if (now.canUse) BoxAct(w.keepMine, onPress: () => widget.onMine(widget.routine)),
                    if (now.canUse) BoxAct(w.useTheirs, onPress: () => widget.onTheirs(widget.routine)),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
