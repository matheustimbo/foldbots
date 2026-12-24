// The bot the owner is making: what they filled in, what still misses, and the command it becomes. Pure.
import 'dart:convert';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'collections.dart';
import 'plain_table.dart';
import 'read.dart';
import 'state.dart';
import 'text.dart';

/// The longest name and function, and the most bots and conversations: the contract's bounds.
const nameMax = 40;
const jobMax = 24;
const botsMax = 50;
const conversationsMax = 100;
const _folderNameMax = 64;

/// A longer name stays out of the app's sentences about a bot that is being made.
const _spokenMax = 18;

const firstLook = Look(
  shape: ShapeKnown.sheet,
  color: BotColorKnown.mint,
  eyes: EyesKnown.oval,
  mouth: MouthKnown.smile,
  cheek: CheekKnown.plain,
  temperament: TemperamentKnown.curious,
);
const Work _firstWork = (
  strength: StrengthKnown.strongest,
  acts: ActsKnown.directly,
  publishes: PublishesKnown.asksToSend,
);

/// The parts a new face is made of: those the avatars draw now. The contract still knows older ones.
const lookShapes = [
  ShapeKnown.sheet,
  ShapeKnown.pebble,
  ShapeKnown.arch,
  ShapeKnown.tent,
  ShapeKnown.kite,
  ShapeKnown.ears,
  ShapeKnown.drop,
  ShapeKnown.loaf,
];
const lookColors = BotColorKnown.values;
const lookEyes = [
  EyesKnown.round,
  EyesKnown.oval,
  EyesKnown.line,
  EyesKnown.moon,
  EyesKnown.block,
  EyesKnown.wide,
];
const lookMouths = [
  MouthKnown.none,
  MouthKnown.straight,
  MouthKnown.smile,
  MouthKnown.smirk,
  MouthKnown.dot,
  MouthKnown.frown,
];
const lookCheeks = [
  CheekKnown.plain,
  CheekKnown.glasses,
  CheekKnown.brows,
  CheekKnown.crease,
  CheekKnown.band,
  CheekKnown.spot,
];
const lookTemperaments = TemperamentKnown.values;

/// A number in [0, 1).
typedef Random = double Function();

T _pick<T>(List<T> of, Random random) => of[(random() * of.length).floor()];

/// How often a face drawn at random has nothing extra.
const _plainOdds = 0.55;

/// Another face for the same character.
Look drawnLook(Look look, Random random) => Look(
  shape: _pick(lookShapes, random),
  color: _pick(lookColors, random),
  eyes: _pick(lookEyes, random),
  mouth: _pick(lookMouths, random),
  cheek: random() < _plainOdds ? CheekKnown.plain : _pick(lookCheeks, random),
  temperament: look.temperament,
);

Look _firstLookOfAll(Random random) {
  final temperament = _pick(lookTemperaments, random);
  return Look(
    shape: _pick(lookShapes, random),
    color: _pick(lookColors, random),
    eyes: _pick(lookEyes, random),
    mouth: _pick(lookMouths, random),
    cheek: CheekKnown.plain,
    temperament: temperament,
  );
}

bool sameLook(Look a, Look b) =>
    a.shape == b.shape &&
    a.color == b.color &&
    a.eyes == b.eyes &&
    a.mouth == b.mouth &&
    a.cheek == b.cheek &&
    a.temperament == b.temperament;

/// The page for the next bot. Only the service knows that there never was one.
MakePage pageFor(ClientState state) =>
    state.hadBots == false ? MakePage.guided : MakePage.quick;

/// [last]: the bot made last, which the quick page starts from.
BotDraft newDraft(MakePage page, Random random, [BotId? last]) => BotDraft(
  page: page,
  look: page == MakePage.guided ? firstLook : _firstLookOfAll(random),
  name: '',
  job: '',
  folder: const FreshPick(),
  work: _firstWork,
  answered: const {},
  at: MakeStep.look,
  touched: false,
  follows: page == MakePage.quick ? last : null,
);

/// The bot made last whose way of working the service can tell.
BotId? lastMade(ClientState state) =>
    state.bots.reversed.find((b) => b.madeInFile != true)?.botId;

/// How a bot works, as the next one starts.
Work workOf(BotSettings settings) => (
  strength: settings.strength,
  acts: settings.acts,
  publishes: settings.publishes,
);

/// Whether the owner can make a bot here at all.
bool canMakeBots(ClientState state) =>
    offers(state, AbilityKnown.makeBots) && state.spaces.isNotEmpty;

enum FullOf { bots, conversations }

/// Which bound leaves no room for one more bot. The service refuses without saying which.
FullOf? fullOf(ClientState state) {
  if (state.bots.length >= botsMax) return FullOf.bots;
  return state.channels.length >= conversationsMax
      ? FullOf.conversations
      : null;
}

/// The draft with only what this service takes: it may offer less than when the owner began.
BotDraft takenBy(ClientState state, BotDraft draft) {
  final (:strength, :acts, :publishes) = draft.work;
  final keepsFolder =
      draft.folder is FreshPick || offers(state, AbilityKnown.existingFolders);
  final keepsActs =
      acts != ActsKnown.asksFirst || offers(state, AbilityKnown.asksFirst);
  final keepsPublishes =
      publishes != PublishesKnown.onItsOwn ||
      offers(state, AbilityKnown.publishOnItsOwn);
  if (keepsFolder && keepsActs && keepsPublishes) return draft;
  return draft.copyWith(
    folder: keepsFolder ? null : (const FreshPick(),),
    work: (
      strength: strength,
      acts: keepsActs ? acts : _firstWork.acts,
      publishes: keepsPublishes ? publishes : _firstWork.publishes,
    ),
  );
}

final _spaces = RegExp(r'\s+', unicode: true);

/// A name or a function as it is sent: one line, with no space around it.
String tidy(String text) => wellFormed(text).replaceAll(_spaces, ' ').trim();

/// Something was written.
bool isGiven(String text) => !isBlank(tidy(text));

/// Two names an owner would take for the same: the case, the accents and the spaces do not tell them apart.
bool sameName(String a, String b) => plainName(a) == plainName(b);

final _plainOf = Map<int, String>.fromIterables(
  plainFrom.runes,
  plainTo.split('|'),
);
final _marks = RegExp('[\u0300-\u036f]');

/// A name as it is compared with others, by the service's own rule, in
/// `crates/central/src/names.rs`. The marks of other scripts are vowels and tones, and stay.
String plainName(String text) => [
  for (final rune in wellFormed(text).runes)
    _plainOf[rune] ?? String.fromCharCode(rune).toLowerCase(),
].join().replaceAll(_marks, '').split(_spaces).where((w) => w != '').join(' ');

/// The bot that a command made, for when the service does not say so: it came to offer less, or it
/// no longer knows the command and finds the name taken. No two bots share a name, and one that
/// also does and looks the same is that one.
({BotId botId, ChannelId channelId})? madeBy(
  ClientState state,
  MakeBot command,
) {
  final bot = state.bots.find(
    (b) =>
        b.name == command.name &&
        b.job == command.job &&
        sameLook(b.look, command.look),
  );
  if (bot == null) return null;
  final channel = state.channels.find(
    (c) => c.name == null && c.botIds.contains(bot.botId),
  );
  return channel == null
      ? null
      : (botId: bot.botId, channelId: channel.channelId);
}

/// The bot's name in the app's sentences, or null for one that is missing or too long for them.
String? spokenInDraft(BotDraft draft) =>
    !isGiven(draft.name) || codePoints(tidy(draft.name)) > _spokenMax
    ? null
    : tidy(draft.name);

enum HolderKind { bot, channel, space }

/// Who already has a name.
typedef NameHolder = ({HolderKind by, String name});

enum BotField { name, job, folder }

/// What stops a bot from being made or saved.
sealed class Wrong {
  const Wrong(this.field);
  final BotField field;
}

final class WrongMissing extends Wrong {
  const WrongMissing(super.field);
}

final class WrongTaken extends Wrong {
  const WrongTaken(this.holder) : super(BotField.name);
  final NameHolder holder;
}

NameHolder? nameHolder(ClientState state, String name, {BotId? but}) {
  final bot = state.bots.find((b) => b.botId != but && sameName(b.name, name));
  if (bot != null) return (by: HolderKind.bot, name: bot.name);
  for (final Channel(name: called) in state.channels) {
    if (called != null && sameName(called, name)) {
      return (by: HolderKind.channel, name: called);
    }
  }
  final space = state.spaces.find((s) => sameName(s.name, name));
  return space == null ? null : (by: HolderKind.space, name: space.name);
}

/// What stops the draft, as far as this client can tell, in the order of the fields.
List<Wrong> wrongWith(ClientState state, BotDraft draft) {
  final holder = nameHolder(state, draft.name);
  return [
    if (!isGiven(draft.name))
      const WrongMissing(BotField.name)
    else if (holder != null)
      WrongTaken(holder),
    if (!isGiven(draft.job)) const WrongMissing(BotField.job),
    if (draft.folder == null) const WrongMissing(BotField.folder),
  ];
}

/// The fields with nothing in them yet, in order.
List<BotField> emptyFields(BotDraft draft) => [
  if (!isGiven(draft.name)) BotField.name,
  if (!isGiven(draft.job)) BotField.job,
  if (draft.folder == null) BotField.folder,
];

// The guided page

/// The questions still to come after the one that is open.
List<MakeStep> stepsLeft(BotDraft draft) => [
  for (final step in MakeStep.values)
    if (step != MakeStep.rest &&
        step != draft.at &&
        !draft.answered.contains(step))
      step,
];

/// The open question is answered: the page goes to the first one that is not.
BotDraft goOn(BotDraft draft) {
  if (draft.at == MakeStep.rest) return draft;
  final answered = {...draft.answered, draft.at};
  final next = MakeStep.values.firstWhere(
    (s) => s == MakeStep.rest || !answered.contains(s),
  );
  return draft.copyWith(answered: answered, at: next, touched: true);
}

// The folder

final _notInFolderName = RegExp('[^a-z0-9]+');
final _hyphenAtEnd = RegExp(r'^-|-$');

/// The name of the folder made for a bot: its function in small letters, with no accents, and
/// hyphens between the words.
String freshFolderName(String job) {
  final all = plainName(job).replaceAll(_notInFolderName, '-');
  final name = all
      .substring(0, all.length < _folderNameMax ? all.length : _folderNameMax)
      .replaceAll(_hyphenAtEnd, '');
  return name == '' ? 'bot' : name;
}

/// The folder where the bots get theirs, in the owner's home.
const botsFolder = FolderPath('FoldBots');

/// The name it is expected to get beside those there. The computer has the last word, and the
/// answer says it.
String expectedFolderName(String job, Iterable<String> there) {
  final name = freshFolderName(job);
  final taken = {for (final n in there) n.toLowerCase()};
  var free = name;
  for (var n = 2; taken.contains(free); n++) {
    free = '$name-$n';
  }
  return free;
}

// The command

/// The command that makes the bot, or null while something misses. [role]: what it is for, in a
/// sentence the owner saw.
MakeBot? makeCommand(ClientState state, BotDraft asked, String? role) {
  final draft = takenBy(state, asked);
  final folder = draft.folder;
  if (!canMakeBots(state) || folder == null || emptyFields(asked).isNotEmpty) {
    return null;
  }
  return MakeBot(
    spaceId: state.spaces.first.spaceId,
    name: tidy(draft.name),
    job: tidy(draft.job),
    look: draft.look,
    folder: switch (folder) {
      FreshPick() => FreshFolder(
        name: NewFolderName(freshFolderName(draft.job)),
      ),
      PlacePick(:final choice) => choice,
    },
    acts: draft.work.acts,
    publishes: draft.work.publishes,
    strength: draft.work.strength,
    role: role,
  );
}

// What stays on the device

/// What the device keeps of the page that makes a bot: what is filled in, and the exact text of
/// one that was asked for and has no answer yet, which goes again under the same id.
typedef KeptDraft = ({BotDraft? draft, KeptAsked? asked});

/// [clientId]: who this device was to the service that it was asked of. Each service draws its own, so
/// it says whether the one that answers now is that one. Null: an app that did not write it kept this.
typedef KeptAsked = ({String text, ClientId? clientId});

const _keptVersion = 1;

/// In the shape the React app writes, so that one goes on from what the other kept.
String? encodeKept(KeptDraft kept) {
  final (:draft, :asked) = kept;
  if (draft == null && asked == null) return null;
  return jsonEncode({
    'version': _keptVersion,
    'draft': draft == null
        ? null
        : {
            'page': draft.page.name,
            'look': draft.look.toJson(),
            'name': draft.name,
            'job': draft.job,
            'folder': switch (draft.folder) {
              null => null,
              FreshPick() => {'kind': 'fresh'},
              PlacePick(isNew: true, :final path) => {
                'kind': 'make',
                'path': path.value,
              },
              PlacePick(:final path, :final git) => {
                'kind': 'use',
                'path': path.value,
                'git': git,
              },
            },
            'strength': draft.work.strength.toJson(),
            'acts': draft.work.acts.toJson(),
            'publishes': draft.work.publishes.toJson(),
            'answered': [for (final step in draft.answered) step.name],
            'at': draft.at.name,
            'touched': draft.touched,
            'follows': draft.follows?.value,
          },
    'asked': asked == null ? null : _encodeAsked(asked),
  });
}

Map<String, Object?> _encodeAsked(KeptAsked asked) => {
  'text': asked.text,
  'clientId': ?asked.clientId?.value,
};

/// A channel that was asked for and has no answer yet. An app of before reads no command in it, and so
/// sends none.
String? encodeKeptChannel(KeptAsked? asked) => asked == null
    ? null
    : jsonEncode({'version': _keptVersion, 'asked': _encodeAsked(asked)});

/// What [encodeKeptChannel] wrote, or the bare text of the command, as an app of before kept it.
KeptAsked? decodeKeptChannel(String? text) => text == null
    ? null
    : decodeKept(text).asked ?? (text: text, clientId: null);

/// What the device kept, or nothing when this version of the app cannot read it.
KeptDraft decodeKept(String? text) {
  const none = (draft: null, asked: null);
  if (text == null) return none;
  try {
    final Object? kept = jsonDecode(text);
    if (kept is! Map<String, Object?> || kept['version'] != _keptVersion) {
      return none;
    }
    return (
      draft: switch (kept['draft']) {
        null => null,
        final Map<String, Object?> draft => _decodeDraft(draft),
        _ => throw const FormatException('not a draft'),
      },
      asked: switch (kept['asked']) {
        {'text': final String text, 'clientId': final String clientId} => (
          text: text,
          clientId: ClientId(clientId),
        ),
        {'text': final String text} => (text: text, clientId: null),
        _ => null,
      },
    );
  } on FormatException {
    return none;
  } on ContractDecodeError {
    return none;
  }
}

BotDraft _decodeDraft(Map<String, Object?> o) {
  String text(Object? value, int max) => value is String
      ? String.fromCharCodes(value.runes.take(max))
      : throw const FormatException('not a text');
  final answered = switch (o['answered']) {
    final List<Object?> steps => steps,
    _ => const <Object?>[],
  };
  return BotDraft(
    page: o['page'] == 'guided' ? MakePage.guided : MakePage.quick,
    look: Look.fromJson(o['look']),
    name: text(o['name'], nameMax),
    job: text(o['job'], jobMax),
    folder: switch (o['folder']) {
      null => null,
      {'kind': 'fresh'} => const FreshPick(),
      final Map<String, Object?> pick => switch (FolderChoice.fromJson(pick)) {
        MakeFolder(:final path) => PlacePick(path, isNew: true),
        UseFolder(:final path) => PlacePick(
          path,
          isNew: false,
          git: pick['git'] == true,
        ),
        _ => throw const FormatException('not a folder'),
      },
      _ => throw const FormatException('not a folder'),
    },
    work: (
      strength: Strength.fromJson(o['strength']),
      acts: Acts.fromJson(o['acts']),
      publishes: Publishes.fromJson(o['publishes']),
    ),
    answered: {
      for (final step in MakeStep.values)
        if (step != MakeStep.rest && answered.contains(step.name)) step,
    },
    at: MakeStep.values.find((s) => s.name == o['at']) ?? MakeStep.look,
    touched: o['touched'] == true,
    follows: null,
  );
}
