import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

/// Made-up bots and conversations for the tests, and for the app before it has a service.

const owner = PersonId('owner');

/// 26 December 2026, 14:30 UTC: "now" for whatever the kit writes.
final noon = DateTime.utc(2026, 12, 26, 14, 30);

Timestamp minutesBefore(int minutes) =>
    Timestamp('${noon.subtract(Duration(minutes: minutes)).toIso8601String().split('.').first}Z');

BotId botNamed(String name) => BotId('bot-$name');
ChannelId talkWith(String name) => ChannelId('talk-$name');

Look lookOf(BotColor color) => Look(
  shape: ShapeKnown.values.first,
  color: color,
  eyes: EyesKnown.values.first,
  mouth: MouthKnown.values.first,
  cheek: CheekKnown.values.first,
  temperament: TemperamentKnown.calm,
);

Bot bot(
  String name, {
  String? job,
  BotActivity activity = BotActivityKnown.idle,
  BotColor color = BotColorKnown.peach,
  bool pinned = false,
  bool? paused,
  BotTrouble? trouble,
  FolderNotice? folderNotice,
}) => Bot(
  botId: botNamed(name),
  name: name,
  job: job,
  role: '',
  look: lookOf(color),
  pinned: pinned,
  activity: activity,
  paused: paused,
  trouble: trouble,
  folderNotice: folderNotice,
);

/// Another device of the owner's, that came in ten minutes ago.
Device device(String name, {String? by, bool noticed = false}) => Device(
  clientId: ClientId('device-$name'),
  name: name,
  addedAt: minutesBefore(10),
  lastSeenAt: minutesBefore(1),
  way: DeviceWayKnown.network,
  noticed: noticed,
  addedBy: by == null ? null : ClientId('device-$by'),
);

/// That a device put a bot in a folder of the owner's.
FolderNotice leftIn(
  String folder, {
  String id = 'n1',
  String by = 'Telefone azul',
  int waiting = 0,
  int minutes = 10,
}) => FolderNotice(
  noticeId: FolderNoticeId(id),
  clientId: ClientId('device-$by'),
  deviceName: by,
  folderName: FolderName(folder),
  at: minutesBefore(minutes),
  waiting: waiting,
);

/// A bot in a folder of the owner's, where another device put it.
Bot inFolder(String name, {FolderNotice? notice}) => bot(name, folderNotice: notice ?? leftIn('fotos'));

MessagePreview said(String text, {int minutes = 5, Author author = const PersonAuthor(personId: owner)}) =>
    MessagePreview(
      messageId: MessageId('m-$minutes-${text.hashCode}'),
      author: author,
      text: text,
      sentAt: minutesBefore(minutes),
    );

/// The conversation of one bot.
Channel talk(String name, {MessagePreview? last, int unread = 0}) => Channel(
  channelId: talkWith(name),
  name: null,
  botIds: [botNamed(name)],
  unread: unread,
  readUpTo: null,
  lastMessage: last,
);

Channel channel(String id, String name, List<String> bots, {MessagePreview? last, int unread = 0}) => Channel(
  channelId: ChannelId(id),
  name: name,
  botIds: [for (final bot in bots) botNamed(bot)],
  unread: unread,
  readUpTo: null,
  lastMessage: last,
);

RequestSummary asks(String name, String summary, {ChannelId? channelId, int minutes = 4, String id = ''}) =>
    RequestSummary(
      requestId: BotRequestId('ask-$name$id'),
      botId: botNamed(name),
      channelId: channelId ?? talkWith(name),
      openedAt: minutesBefore(minutes),
      title: 'Request',
      summary: ClaimedSummary(summary),
      kind: RequestKindKnown.runCommand,
    );

/// A state with [bots], each with its conversation, and [channels] beside those.
ClientState space(
  List<Bot> bots, {
  List<Channel>? talks,
  List<Channel> channels = const [],
  List<RequestSummary> requests = const [],
  List<RemovedBot>? removedBots,
}) {
  final all = [...talks ?? bots.map((bot) => talk(bot.name)), ...channels];
  const read = TaskPages(isRead: true, hasOlder: false);
  return ClientState(
    status: ConnectionStatus.live,
    serviceVersion: contractVersion,
    abilities: AbilityKnown.values.toSet(),
    space: const SpaceProfile(name: 'Oficina'),
    spaces: const [Space(spaceId: SpaceId('space-1'), name: 'Oficina')],
    owner: owner,
    bots: bots,
    channels: all,
    recent: [for (final channel in all) channel.channelId],
    requests: requests,
    removedBots: removedBots,
    routines: const HeldRoutines(pages: RoutinePages(isRead: true, hasOlder: false)),
    tasks: HeldTasks(open: read, ended: {null: read, for (final bot in bots) bot.botId: read}),
  );
}

/// The state after bot [name] changed to [activity].
ClientState doing(ClientState state, String name, BotActivity activity) => state.copyWith(
  bots: [
    for (final each in state.bots)
      each.name == name
          ? bot(name, job: each.job, activity: activity, color: each.look.color, pinned: each.pinned)
          : each,
  ],
);

/// The state after a message came to the conversation [channelId].
ClientState hears(ClientState state, ChannelId channelId, MessagePreview last, {int unread = 1}) => state.copyWith(
  channels: [
    for (final each in state.channels)
      each.channelId != channelId
          ? each
          : Channel(
              channelId: channelId,
              name: each.name,
              botIds: each.botIds,
              unread: unread,
              readUpTo: each.readUpTo,
              lastMessage: last,
            ),
  ],
);

extension Changes on FakeClient {
  /// The state becomes what [to] makes of it.
  void change(ClientState Function(ClientState state) to) => put(to(state));
}
