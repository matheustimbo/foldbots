// What the client holds. Nothing here changes in place: `reduce.dart` gives a new state for each
// command that is sent and each frame that arrives. Never change a list or a map of it.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'files.dart';
import 'history.dart';
import 'routines.dart';
import 'status.dart';
import 'tasks.dart';

/// `outdated`: the service no longer serves this version of the app. Only a new version helps.
enum ConnectionStatus { connecting, live, offline, outdated }

/// The owner's answer to a request, from the moment it is sent until the request ends.
final class Answer {
  const Answer({
    required this.commandId,
    required this.reply,
    required this.status,
  });
  final CommandId commandId;
  final RequestReply reply;
  final Delivery status;
}

/// A message the owner posted, shown until the service's own copy of it arrives. A text past the
/// contract's bound goes as several, which share a [textId]: the id of the first.
final class Outgoing {
  const Outgoing({
    this.attachments = const [],
    required this.commandId,
    required this.textId,
    required this.channelId,
    required this.text,
    required this.status,
    this.to,
  });
  final CommandId commandId;
  final CommandId textId;
  final ChannelId channelId;
  final String text;

  /// The bots it is for. Null: all of the channel.
  final List<BotId>? to;
  final Delivery status;

  final List<AttachmentRef> attachments;

  Outgoing now(Delivery status) => Outgoing(
    attachments: attachments,
    commandId: commandId,
    textId: textId,
    channelId: channelId,
    text: text,
    to: to,
    status: status,
  );
}

/// A whole request as the service gave it to this client, with the token an approval returns.
final class RequestDetailRead {
  const RequestDetailRead({required this.request, required this.approvalToken});
  final BotRequest request;
  final ApprovalToken approvalToken;
}

/// A request that ended while this client watched.
final class WatchedEnd {
  const WatchedEnd({
    required this.request,
    required this.resolution,
    required this.after,
  });
  final RequestSummary request;

  /// Null when a state read no longer listed the request: it ended, and the client missed how.
  final Resolution? resolution;

  /// The newest message held when it ended. Null: it ended before every message held. Only for a
  /// request whose own place the service did not say.
  final MessageId? after;
}

/// Consecutive requests of a channel that no longer wait, up to the one opened last.
final class EndedPage {
  const EndedPage({
    required this.requests,
    required this.hasOlder,
    required this.isStale,
  });

  /// The one opened first first.
  final List<EndedRequest> requests;
  final bool hasOlder;

  /// Read before the last state read: shown until it is read again.
  final bool isStale;
}

/// The reads the client owes the service after an event it could not apply.
final class Owed {
  const Owed({this.state = false, this.pages = const {}});
  final bool state;

  /// Channels whose newest page to read.
  final Set<ChannelId> pages;
}

// Devices

/// How the link this client made ended.
sealed class LinkEnding {
  const LinkEnding();
}

final class LinkUsed extends LinkEnding {
  const LinkUsed(this.clientId, {required this.again});
  final ClientId clientId;

  /// The device was in the list when the link was made, and was authorised once more.
  final bool again;
}

enum LinkOver implements LinkEnding {
  expired,
  cancelled,
  replaced,

  /// Its time is over by this client's clock, and the service did not say yet.
  timeOver,

  /// No more is known.
  over,

  /// As the owner asked on this screen.
  cancelledHere,
}

/// The link this client made for another device.
sealed class DeviceLink {
  const DeviceLink();
}

final class LinkMaking extends DeviceLink {
  const LinkMaking(this.commandId);
  final CommandId commandId;
}

final class LinkOpen extends DeviceLink {
  const LinkOpen({
    required this.linkId,
    required this.code,
    required this.address,
    required this.endsAt,
    required this.known,
    this.cancel,
  });
  final DeviceLinkId linkId;

  /// Whoever has it gets in. It is here while the link is open, and nowhere else.
  final DeviceLinkCode code;

  /// Where the other device opens it. Null: the service names no address.
  final String? address;

  /// By the client's clock, in ms.
  final int endsAt;

  /// The devices in the list when it was made.
  final Set<ClientId> known;

  /// The owner cancels it: [Sending] until the service says that it did, and [Failed] when it did
  /// not. It lets a device in all the while. Null: they did not.
  final Delivery? cancel;

  LinkOpen cancelled(Delivery? cancel) => LinkOpen(
    linkId: linkId,
    code: code,
    address: address,
    endsAt: endsAt,
    known: known,
    cancel: cancel,
  );

  @override
  String toString() => 'LinkOpen(…)';
}

final class LinkEnded extends DeviceLink {
  const LinkEnded(this.linkId, this.ending, {this.at});
  final DeviceLinkId linkId;
  final LinkEnding ending;

  /// When, by the service. Null when it did not say.
  final Timestamp? at;
}

final class LinkFailed extends DeviceLink {
  const LinkFailed(this.reason);
  final Reason reason;
}

/// What the app notes of a device before it removes it: the service moves those it let in to
/// another author at once.
final class RemovedDevice {
  const RemovedDevice({
    required this.clientId,
    required this.name,
    required this.letIn,
    required this.looked,
  });
  final ClientId clientId;
  final String name;

  /// Who had come in by it, this device too.
  final List<ClientId> letIn;

  /// The owner looked at them. The note stays while one of them is in of which only it says that
  /// its author was removed.
  final bool looked;
}

// How this device gets in

/// Why this device gets no further.
sealed class Barred {
  const Barred();
}

/// The service said so.
final class BarredByService extends Barred {
  const BarredByService(this.refusal);
  final EntryRefusal refusal;

  @override
  bool operator ==(Object other) =>
      other is BarredByService && other.refusal == refusal;
  @override
  int get hashCode => refusal.hashCode;
  @override
  String toString() => 'BarredByService(${refusal.toJson()})';
}

enum BarredHere implements Barred {
  /// The device does not keep its key, so no link would let it in for good.
  notKept,

  /// The code has not the shape of one.
  linkCut,
}

/// What the app has to say of this device at the service's door, in place of the space.
sealed class Entry {
  const Entry();
}

/// It has a link, and waits for the owner to say what the device is called.
final class EntryNaming extends Entry {
  const EntryNaming(this.name);

  /// What it would call itself.
  final String name;
}

final class EntryPairing extends Entry {
  const EntryPairing(this.name);
  final String name;
}

/// A link let it in just now, by this name.
final class EntryPaired extends Entry {
  const EntryPaired(this.name);
  final String name;
}

/// It was authorised already when it opened a link, which it did not use. Said until the owner goes on.
final class EntryAlreadyIn extends Entry {
  const EntryAlreadyIn();
}

/// Nothing more is asked until the app starts again, or the owner tries the same link again.
final class EntryBarred extends Entry {
  const EntryBarred(this.why, {required this.lostText, required this.others});
  final Barred why;

  /// The owner had written something that was not sent.
  final bool lostText;

  /// Whether another device was in then. Null when the app cannot know.
  final bool? others;
}

// Bots and channels the owner makes and changes

/// What the service made for the last `makeBot`.
typedef MadeBot = ({BotId botId, ChannelId channelId, FolderPath? folder});

/// The bot the owner asked for last. While it is [Sending], whether it was made is not known.
final class Making {
  const Making({
    required this.commandId,
    required this.command,
    required this.status,
    this.made,
  });
  final CommandId commandId;
  final MakeBot command;
  final Delivery status;

  /// There once it is [Accepted]. Its folder is null when the service did not say it.
  final MadeBot? made;
}

/// What the owner asked of a channel last: to make it, to change it or to remove it. While it is
/// [Sending], whether it happened is not known.
final class ChannelAct {
  const ChannelAct({
    required this.commandId,
    required this.command,
    required this.name,
    required this.status,
    this.channelId,
  });
  final CommandId? commandId;

  /// A [MakeChannel], an [EditChannel] or a [RemoveChannel].
  final Command command;

  /// What the channel was called when they asked.
  final String name;
  final Delivery status;

  /// There once it is [Accepted].
  final ChannelId? channelId;

  ChannelAct now(Delivery status, [ChannelId? channelId]) => ChannelAct(
    commandId: commandId,
    command: command,
    name: name,
    status: status,
    channelId: channelId,
  );
}

/// The folders inside one, as the computer had them when they were read.
final class FolderList {
  const FolderList({this.folders = const [], this.more = true, this.failed});

  /// In the order the service gives.
  final List<FolderEntry> folders;

  /// There are more, still to be read.
  final bool more;

  /// Why the last read failed.
  final Failed? failed;
}

/// The owner's own home: the folder with no name.
const homeFolder = FolderPath('');

/// What a client reads of a bot's notices, and which ones it asked about.
final class NoticesRead {
  const NoticesRead({required this.asked, required this.notices});

  /// `noticeKey` of the notice shown when they were asked for.
  final String asked;

  /// Null until they are read, and when the service refused.
  final List<FolderNotice>? notices;
}

/// How a bot works, as the service said it last.
final class SettingsRead {
  const SettingsRead({this.settings, required this.isStale, this.reason});
  final BotSettings? settings;

  /// It may be another by now.
  final bool isStale;

  /// Why the last read failed.
  final Reason? reason;

  SettingsRead get aged =>
      SettingsRead(settings: settings, isStale: true, reason: reason);

  /// To be read again, also after a read that failed.
  SettingsRead get wanted => SettingsRead(settings: settings, isStale: true);
}

/// What became of the last changes the owner saved to a bot.
final class Saving {
  const Saving({
    required this.commandId,
    required this.command,
    required this.status,
  });
  final CommandId commandId;
  final EditBot command;
  final ActStatus status;

  Saving now(ActStatus status) =>
      Saving(commandId: commandId, command: command, status: status);
}

/// A pause or its end, as the owner asked for it. [Accepted] until the app said so.
final class Pausing {
  const Pausing({required this.paused, required this.status});
  final bool paused;
  final ActStatus status;
}

/// Where a new bot works.
sealed class FolderPick {
  const FolderPick();
}

/// In a folder named after its function.
final class FreshPick extends FolderPick {
  const FreshPick();
}

/// In a folder that exists, or one the owner named.
final class PlacePick extends FolderPick {
  const PlacePick(this.path, {required this.isNew, this.git = false});
  final FolderPath path;

  /// It is made with the bot.
  final bool isNew;

  /// It is a project with git.
  final bool git;

  FolderChoice get choice =>
      isNew ? MakeFolder(path: path) : UseFolder(path: path);

  @override
  bool operator ==(Object other) =>
      other is PlacePick &&
      other.path == path &&
      other.isNew == isNew &&
      other.git == git;
  @override
  int get hashCode => Object.hash(path, isNew, git);
}

/// How a bot works.
typedef Work = ({Strength strength, Acts acts, Publishes publishes});

/// `guided`: one question at a time, for the first bot of all.
enum MakePage { guided, quick }

/// The questions of the guided page, in order. `rest` has none: it is where the page ends.
enum MakeStep { look, name, job, folder, rest }

/// The bot the owner is filling in.
final class BotDraft {
  const BotDraft({
    required this.page,
    required this.look,
    required this.name,
    required this.job,
    required this.folder,
    required this.work,
    required this.answered,
    required this.at,
    required this.touched,
    required this.follows,
  });
  final MakePage page;
  final Look look;
  final String name;
  final String job;

  /// Null: one that exists, not chosen yet.
  final FolderPick? folder;
  final Work work;

  /// The questions of the guided page that were answered.
  final Set<MakeStep> answered;

  /// The question that is open.
  final MakeStep at;

  /// The owner changed something since the page opened.
  final bool touched;

  /// The bot it is to work like, until the service says how that one works.
  final BotId? follows;

  BotDraft copyWith({
    Look? look,
    String? name,
    String? job,
    (FolderPick?,)? folder,
    Work? work,
    Set<MakeStep>? answered,
    MakeStep? at,
    bool? touched,
    (BotId?,)? follows,
  }) => BotDraft(
    page: page,
    look: look ?? this.look,
    name: name ?? this.name,
    job: job ?? this.job,
    folder: folder == null ? this.folder : folder.$1,
    work: work ?? this.work,
    answered: answered ?? this.answered,
    at: at ?? this.at,
    touched: touched ?? this.touched,
    follows: follows == null ? this.follows : follows.$1,
  );
}

/// What the owner changed of a bot. Null: they left it as it is.
final class BotChanges {
  const BotChanges({
    this.look,
    this.name,
    this.job,
    this.folder,
    this.strength,
    this.acts,
    this.publishes,
  });
  final Look? look;
  final String? name;
  final String? job;
  final PlacePick? folder;
  final Strength? strength;
  final Acts? acts;
  final Publishes? publishes;

  bool get isEmpty =>
      look == null &&
      name == null &&
      job == null &&
      folder == null &&
      strength == null &&
      acts == null &&
      publishes == null;

  /// These over [before].
  BotChanges over(BotChanges before) => BotChanges(
    look: look ?? before.look,
    name: name ?? before.name,
    job: job ?? before.job,
    folder: folder ?? before.folder,
    strength: strength ?? before.strength,
    acts: acts ?? before.acts,
    publishes: publishes ?? before.publishes,
  );

  /// The changes but for some parts.
  BotChanges without(Set<BotPart> parts) => BotChanges(
    look: parts.contains(BotPart.look) ? null : look,
    name: parts.contains(BotPart.name) ? null : name,
    job: parts.contains(BotPart.job) ? null : job,
    folder: parts.contains(BotPart.folder) ? null : folder,
    strength: parts.contains(BotPart.strength) ? null : strength,
    acts: parts.contains(BotPart.acts) ? null : acts,
    publishes: parts.contains(BotPart.publishes) ? null : publishes,
  );
}

enum BotPart { look, name, job, folder, strength, acts, publishes }

/// The bot the owner is changing.
final class BotEdit {
  const BotEdit(this.botId, this.changes);
  final BotId botId;
  final BotChanges changes;
}

/// The channel the owner is filling in.
final class ChannelDraft {
  const ChannelDraft({
    required this.of,
    required this.name,
    required this.botIds,
  });

  /// The channel it changes, as the service has it. Null: a new one.
  final Channel? of;
  final String name;

  /// In the order they were chosen.
  final List<BotId> botIds;

  ChannelDraft copyWith({String? name, List<BotId>? botIds}) => ChannelDraft(
    of: of,
    name: name ?? this.name,
    botIds: botIds ?? this.botIds,
  );
}

/// What the owner asked of an update last, and what came of it.
final class UpdateAsked {
  const UpdateAsked({
    required this.commandId,
    required this.command,
    required this.known,
    required this.status,
  });
  final CommandId commandId;

  /// A look for a newer version, a start, or a leave.
  final Command command;

  /// The updates that the service told of by then.
  final List<UpdateRunId> known;
  final Delivery status;

  UpdateAsked now(Delivery status) => UpdateAsked(
    commandId: commandId,
    command: command,
    known: known,
    status: status,
  );
}

/// What the client holds of the version that runs, and of a newer one.
final class HeldUpdate {
  const HeldUpdate({
    this.now,
    this.first,
    this.since = 0,
    this.lookedAt,
    this.isLate = false,
    this.asked,
    this.seen = const [],
    this.tells,
    this.hasArrived = false,
  });

  /// As the service said it last. Null when it tells none: it is older than version 6. A lost
  /// connection leaves it as it is.
  final Update? now;

  /// The version that ran when this app read its first state. A page that the service gives came with it.
  final RunningVersionId? first;

  /// When the phase began, by the client's clock, in ms.
  final int since;

  /// When the last look ended, by the same clock. Null when nobody looked.
  final int? lookedAt;

  /// The change of version takes longer than it should.
  final bool isLate;
  final UpdateAsked? asked;

  /// The updates whose end, or that they were left, the owner saw here. The device keeps them.
  final List<UpdateRunId> seen;

  /// The update whose end the page that is open tells: a look that another device made meanwhile
  /// does not take it away.
  final UpdateRunId? tells;

  /// This app loaded itself again because another version runs, and the owner was not told yet.
  final bool hasArrived;

  HeldUpdate copyWith({
    (Update?,)? now,
    RunningVersionId? first,
    int? since,
    (int?,)? lookedAt,
    bool? isLate,
    (UpdateAsked?,)? asked,
    List<UpdateRunId>? seen,
    (UpdateRunId?,)? tells,
    bool? hasArrived,
  }) => HeldUpdate(
    now: now == null ? this.now : now.$1,
    first: first ?? this.first,
    since: since ?? this.since,
    lookedAt: lookedAt == null ? this.lookedAt : lookedAt.$1,
    isLate: isLate ?? this.isLate,
    asked: asked == null ? this.asked : asked.$1,
    seen: seen ?? this.seen,
    tells: tells == null ? this.tells : tells.$1,
    hasArrived: hasArrived ?? this.hasArrived,
  );
}

/// Everything the client holds. [copyWith] takes what may be null as a record of one: `link: (null,)`.
final class ClientState {
  const ClientState({
    this.status = ConnectionStatus.connecting,
    this.entry,
    this.clientId,
    this.serviceVersion,
    this.closed,
    this.position,
    this.owed = const Owed(),
    this.space,
    this.spaceFull,
    this.abilities = const {},
    this.hadBots,
    this.spaces = const [],
    this.computerAway = false,
    this.owner,
    this.bots = const [],
    this.channels = const [],
    this.removedBots,
    this.olderRemoved = false,
    this.removedNotices = const [],
    this.noticesBefore,
    this.folderNotices = const {},
    this.noticesRefused = const {},
    this.faces = const {},
    this.recent = const [],
    this.histories = const {},
    this.faded = const {},
    this.files = const HeldFiles(),
    this.pageRefusals = const {},
    this.requests = const [],
    this.details = const {},
    this.fadedDetails = const {},
    this.requestRefusals = const {},
    this.ended = const [],
    this.endedPages = const {},
    this.away,
    this.pending = const {},
    this.outgoing = const [],
    this.answers = const {},
    this.waitingFull = const {},
    this.signs = const {},
    this.devices,
    this.removals = const {},
    this.removed = const [],
    this.link,
    this.making,
    this.draft,
    this.folders = const {},
    this.edit,
    this.settings = const {},
    this.savings = const {},
    this.pauses = const {},
    this.botRemovals = const {},
    this.channelDraft,
    this.channelActs = const {},
    this.update = const HeldUpdate(),
    this.tasks = const HeldTasks(),
    this.routines = const HeldRoutines(),
  });

  final ConnectionStatus status;

  /// Null when there is nothing to say: the device is in, or the service did not say that it is not.
  final Entry? entry;
  final ClientId? clientId;

  /// The contract version the service speaks. Null until it says.
  final int? serviceVersion;

  /// Why the service closed the last connection, until one is live. Null when it did not say.
  final CloseReason? closed;

  /// The `seq` of the last event applied. Null until the first state read.
  final BigInt? position;
  final Owed owed;

  /// Null until the first state read.
  final SpaceProfile? space;

  /// The service takes no text from a bot and no new request. Null when it does not tell.
  final bool? spaceFull;

  /// What the service lets the owner do, of what this build knows. Empty for one older than version 5.
  final Set<AbilityKnown> abilities;

  /// The owner had a bot once, in any space. Null when the service does not tell.
  final bool? hadBots;

  /// Empty when the service tells none: it is older than version 5.
  final List<Space> spaces;

  /// The service does not reach the computer the bots run on. False when it does not tell.
  final bool computerAway;
  final PersonId? owner;
  final List<Bot> bots;
  final List<Channel> channels;

  /// The bots removed last, the one removed first first. Null when the service tells none.
  final List<RemovedBot>? removedBots;

  /// Bots were removed before the ones held, and their conversations can be read.
  final bool olderRemoved;

  /// The notices of bots removed before those.
  final List<RemovedBotNotice> removedNotices;

  /// There are more of them, of bots removed before this one. Null when all were read.
  final BotId? noticesBefore;

  /// Every notice of a bot, where the owner looked at them.
  final Map<BotId, NoticesRead> folderNotices;

  /// Those that the service did not dismiss when it was last asked to.
  final Set<FolderNoticeId> noticesRefused;

  /// The bots that wrote what is held and are gone, by what the pages of messages say of them.
  final Map<BotId, BotFace> faces;

  /// The channels, the one with the newest message first.
  final List<ChannelId> recent;
  final Map<ChannelId, History> histories;

  /// What a dropped history showed, until it is read again.
  final Map<ChannelId, List<Message>> faded;

  /// The files that the messages held show.
  final HeldFiles files;

  /// Why a channel's last history read failed.
  final Map<ChannelId, Reason> pageRefusals;

  /// Open requests, oldest first.
  final List<RequestSummary> requests;
  final Map<BotRequestId, RequestDetailRead> details;

  /// What a dropped detail showed, until it is read again. Its token is not used.
  final Map<BotRequestId, RequestDetailRead> fadedDetails;

  /// Why a request's last read failed.
  final Map<BotRequestId, Reason> requestRefusals;

  /// The requests that ended while this client watched, oldest first.
  final List<WatchedEnd> ended;

  /// The requests of each channel that no longer wait, as the service keeps them.
  final Map<ChannelId, EndedPage> endedPages;
  final AwayNotice? away;

  /// Commands with no final answer yet, in the order they were made.
  final Map<CommandId, Command> pending;
  final List<Outgoing> outgoing;
  final Map<BotRequestId, Answer> answers;

  /// The conversations whose bot has as many messages waiting as the service keeps.
  final Set<ChannelId> waitingFull;

  /// When each bot last gave a sign of work, by the service's clock, in ms.
  final Map<BotId, int> signs;

  /// The owner's devices, the one added first first. Null when the service tells none: it is older than version 4.
  final List<Device>? devices;

  /// The devices the owner removes.
  final Map<ClientId, ActStatus> removals;

  /// The devices this client removed, or is removing, while someone they let in is to be looked at, or in the list with no word of the service on its author.
  final List<RemovedDevice> removed;
  final DeviceLink? link;
  final Making? making;

  /// The bot the owner is filling in.
  final BotDraft? draft;

  /// By the path from the owner's home. [homeFolder] is the home itself.
  final Map<FolderPath, FolderList> folders;

  /// The bot the owner is changing.
  final BotEdit? edit;
  final Map<BotId, SettingsRead> settings;
  final Map<BotId, Saving> savings;
  final Map<BotId, Pausing> pauses;

  /// One whose bot is gone took effect. It stays until the app said so.
  final Map<BotId, ActStatus> botRemovals;

  /// The channel the owner is filling in, on the page that is open.
  final ChannelDraft? channelDraft;

  /// By the channel each is about. Null: one that is being made.
  final Map<ChannelId?, ChannelAct> channelActs;

  /// The version of FoldBots that runs, and a newer one.
  final HeldUpdate update;

  /// Those that the service told of. There is none while it does not offer them.
  final HeldTasks tasks;

  /// The routines of the bots.
  final HeldRoutines routines;

  ClientState copyWith({
    ConnectionStatus? status,
    (Entry?,)? entry,
    (ClientId?,)? clientId,
    (int?,)? serviceVersion,
    (CloseReason?,)? closed,
    (BigInt?,)? position,
    Owed? owed,
    (SpaceProfile?,)? space,
    (bool?,)? spaceFull,
    Set<AbilityKnown>? abilities,
    (bool?,)? hadBots,
    List<Space>? spaces,
    bool? computerAway,
    (PersonId?,)? owner,
    List<Bot>? bots,
    List<Channel>? channels,
    (List<RemovedBot>?,)? removedBots,
    bool? olderRemoved,
    List<RemovedBotNotice>? removedNotices,
    (BotId?,)? noticesBefore,
    Map<BotId, NoticesRead>? folderNotices,
    Set<FolderNoticeId>? noticesRefused,
    Map<BotId, BotFace>? faces,
    List<ChannelId>? recent,
    Map<ChannelId, History>? histories,
    Map<ChannelId, List<Message>>? faded,
    HeldFiles? files,
    Map<ChannelId, Reason>? pageRefusals,
    List<RequestSummary>? requests,
    Map<BotRequestId, RequestDetailRead>? details,
    Map<BotRequestId, RequestDetailRead>? fadedDetails,
    Map<BotRequestId, Reason>? requestRefusals,
    List<WatchedEnd>? ended,
    Map<ChannelId, EndedPage>? endedPages,
    (AwayNotice?,)? away,
    Map<CommandId, Command>? pending,
    List<Outgoing>? outgoing,
    Map<BotRequestId, Answer>? answers,
    Set<ChannelId>? waitingFull,
    Map<BotId, int>? signs,
    (List<Device>?,)? devices,
    Map<ClientId, ActStatus>? removals,
    List<RemovedDevice>? removed,
    (DeviceLink?,)? link,
    (Making?,)? making,
    (BotDraft?,)? draft,
    Map<FolderPath, FolderList>? folders,
    (BotEdit?,)? edit,
    Map<BotId, SettingsRead>? settings,
    Map<BotId, Saving>? savings,
    Map<BotId, Pausing>? pauses,
    Map<BotId, ActStatus>? botRemovals,
    (ChannelDraft?,)? channelDraft,
    Map<ChannelId?, ChannelAct>? channelActs,
    HeldUpdate? update,
    HeldTasks? tasks,
    HeldRoutines? routines,
  }) => ClientState(
    status: status ?? this.status,
    entry: entry == null ? this.entry : entry.$1,
    clientId: clientId == null ? this.clientId : clientId.$1,
    serviceVersion: serviceVersion == null
        ? this.serviceVersion
        : serviceVersion.$1,
    closed: closed == null ? this.closed : closed.$1,
    position: position == null ? this.position : position.$1,
    owed: owed ?? this.owed,
    space: space == null ? this.space : space.$1,
    spaceFull: spaceFull == null ? this.spaceFull : spaceFull.$1,
    abilities: abilities ?? this.abilities,
    hadBots: hadBots == null ? this.hadBots : hadBots.$1,
    spaces: spaces ?? this.spaces,
    computerAway: computerAway ?? this.computerAway,
    owner: owner == null ? this.owner : owner.$1,
    bots: bots ?? this.bots,
    channels: channels ?? this.channels,
    removedBots: removedBots == null ? this.removedBots : removedBots.$1,
    olderRemoved: olderRemoved ?? this.olderRemoved,
    removedNotices: removedNotices ?? this.removedNotices,
    noticesBefore: noticesBefore == null
        ? this.noticesBefore
        : noticesBefore.$1,
    folderNotices: folderNotices ?? this.folderNotices,
    noticesRefused: noticesRefused ?? this.noticesRefused,
    faces: faces ?? this.faces,
    recent: recent ?? this.recent,
    histories: histories ?? this.histories,
    faded: faded ?? this.faded,
    files: files ?? this.files,
    pageRefusals: pageRefusals ?? this.pageRefusals,
    requests: requests ?? this.requests,
    details: details ?? this.details,
    fadedDetails: fadedDetails ?? this.fadedDetails,
    requestRefusals: requestRefusals ?? this.requestRefusals,
    ended: ended ?? this.ended,
    endedPages: endedPages ?? this.endedPages,
    away: away == null ? this.away : away.$1,
    pending: pending ?? this.pending,
    outgoing: outgoing ?? this.outgoing,
    answers: answers ?? this.answers,
    waitingFull: waitingFull ?? this.waitingFull,
    signs: signs ?? this.signs,
    devices: devices == null ? this.devices : devices.$1,
    removals: removals ?? this.removals,
    removed: removed ?? this.removed,
    link: link == null ? this.link : link.$1,
    making: making == null ? this.making : making.$1,
    draft: draft == null ? this.draft : draft.$1,
    folders: folders ?? this.folders,
    edit: edit == null ? this.edit : edit.$1,
    settings: settings ?? this.settings,
    savings: savings ?? this.savings,
    pauses: pauses ?? this.pauses,
    botRemovals: botRemovals ?? this.botRemovals,
    channelDraft: channelDraft == null ? this.channelDraft : channelDraft.$1,
    channelActs: channelActs ?? this.channelActs,
    update: update ?? this.update,
    tasks: tasks ?? this.tasks,
    routines: routines ?? this.routines,
  );
}
