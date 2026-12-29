// The parts of the state that the screens show, each heard on its own.
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'bots.dart';
import 'channels.dart';
import 'collections.dart';
import 'devices.dart';
import 'edit_bot.dart';
import 'history.dart';
import 'notices.dart';
import 'read.dart';
import 'routines.dart';
import 'state.dart';
import 'status.dart';
import 'store.dart';
import 'tasks.dart';
import 'update.dart';
import 'update.dart' as rules show hasNewPage;

/// Where the app stands before any screen of the space: at the door, or in.
typedef DoorView = ({
  Entry? entry,
  ConnectionStatus status,
  CloseReason? closed,

  /// The space was read once, and can be shown, whatever the connection does since.
  bool hasSpace,
});

/// What a conversation shows but for the contents of its messages.
typedef Conversation = ({
  /// The messages, each heard by its own slice. Null: nothing was read yet.
  MessageOrder? order,
  bool hasOlder,

  /// Why the last read failed.
  Reason? refusal,

  /// The bot has as many messages waiting as the service keeps.
  bool isWaitingFull,
});

/// What a request's card shows.
typedef RequestView = ({
  /// Null: it no longer waits.
  RequestSummary? summary,

  /// The whole request. Null until it is read.
  BotRequest? read,

  /// It was read on this connection, so an approval can go.
  bool isFresh,

  /// Why the last read failed.
  Reason? refusal,
  Answer? answer,
});

/// One task, as its page shows it.
typedef TaskView = ({
  /// Null until it is read, and once the service has it no more.
  Task? task,

  /// The owner's message that began it. Null until it is read.
  String? request,

  /// Why the last read failed.
  Reason? refusal,

  /// What came so far of cancelling it.
  ActStatus? cancel,
});

/// What the service lets the owner do now.
typedef Abilities = ({
  bool makeBots,
  bool makeChannels,
  bool pauseBots,
  bool devices,
});

/// The page that edits a bot.
typedef EditView = ({Edited edited, bool isChanged, List<Wrong> wrong});

/// Each getter gives the part it names. Ask for one wherever it is shown: the same part is equal.
final class Slices {
  const Slices(this._store);
  final SliceStore _store;

  /// A part that is not here. [key] must say which it is, together with [T].
  Slice<T> select<T>(
    Object key,
    T Function(ClientState state) read, {
    bool Function(T before, T now)? isSame,
  }) => _store.slice((T, #own, key), read, isSame: isSame);

  Slice<T> _of<T>(
    Object key,
    T Function(ClientState s) read, {
    List<Object?> Function(ClientState s)? inputs,
    bool Function(T a, T b)? isSame,
  }) => _store.slice((#slices, key), read, inputs: inputs, isSame: isSame);

  Slice<DoorView> get door => _of(
    #door,
    (s) => (
      entry: s.entry,
      status: s.status,
      closed: s.closed,
      hasSpace: s.space != null,
    ),
  );
  Slice<ConnectionStatus> get connection => _of(#connection, (s) => s.status);
  Slice<SpaceProfile?> get space => _of(#space, (s) => s.space);
  Slice<List<Space>> get spaces =>
      _of(#spaces, (s) => s.spaces, isSame: sameList);

  /// The space takes nothing more. False when the service does not tell.
  Slice<bool> get isSpaceFull => _of(#spaceFull, (s) => s.spaceFull ?? false);

  /// The service does not reach the computer the bots run on.
  Slice<bool> get isComputerAway => _of(#computer, (s) => s.computerAway);
  Slice<Abilities> get abilities => _of(
    #abilities,
    (s) => (
      makeBots: canMakeBots(s),
      makeChannels: canMakeChannels(s),
      pauseBots: mayPause(s),
      devices: s.devices != null,
    ),
    inputs: (s) => [s.abilities, s.serviceVersion, s.devices, s.spaces],
  );

  // The home

  /// Which rows the home has, in their groups and order.
  Slice<HomeRows> get home => _of(
    #home,
    homeRows,
    inputs: (s) => [s.channels, s.bots, s.requests, s.recent, s.removedBots],
  );

  /// Null once the row is gone.
  Slice<HomeRow?> homeRow(HomeRowId id) => _of(
    (#homeRow, id),
    (s) => _homeRow(s, id),
    inputs: (s) => [
      s.channels,
      s.bots,
      s.requests,
      s.answers,
      s.removedBots,
      s.faces,
      s.abilities,
    ],
  );

  /// Every request that waits for the owner, the oldest first.
  Slice<List<BotRequestId>> get waiting => _of(
    #waiting,
    (s) => [for (final r in s.requests) r.requestId],
    inputs: (s) => [s.requests],
    isSame: sameList,
  );
  Slice<List<Bot>> get bots => _of(#bots, (s) => s.bots, isSame: sameList);
  Slice<List<Channel>> get channels =>
      _of(#channels, (s) => s.channels, isSame: sameList);
  Slice<Bot?> bot(BotId id) => _of((#bot, id), (s) => botById(s, id));

  /// Who wrote a message: a bot of the space, or one that was removed from it.
  Slice<Bot?> writer(BotId id) => _of((#writer, id), (s) => writerIn(s, id));

  // A conversation

  /// The channel as its head shows it: one of the space, or one that a removed bot left.
  Slice<Channel?> talk(ChannelId id) => _of((#talk, id), (s) => talkIn(s, id));
  Slice<Conversation> conversation(ChannelId id) => _of(
    (#conversation, id),
    (s) {
      final shown = shownHistory(s, id);
      return (
        order: shown?.order,
        hasOlder: shown?.hasOlder ?? false,
        refusal: s.pageRefusals[id],
        isWaitingFull: s.waitingFull.contains(id),
      );
    },
    inputs: (s) => [
      s.histories[id],
      s.faded[id],
      s.pageRefusals[id],
      s.waitingFull,
    ],
    isSame: (a, b) =>
        a.hasOlder == b.hasOlder &&
        a.refusal == b.refusal &&
        a.isWaitingFull == b.isWaitingFull &&
        (a.order == null) == (b.order == null) &&
        sameList(a.order?.ids, b.order?.ids),
  );

  /// One message. Null once it is no longer held.
  Slice<Message?> message(ChannelId channelId, MessageId id) => _of(
    (#message, channelId, id),
    (s) => shownHistory(s, channelId)?[id],
    inputs: (s) => [s.histories[channelId], s.faded[channelId]],
  );

  /// The files that stand in a message, in the order in which it shows them.
  Slice<List<MessageFile>> files(MessageId id) =>
      _of((#files, id), (s) => s.files[id], inputs: (s) => [s.files]);

  /// The owner's texts on their way there.
  Slice<List<OutgoingText>> outgoing(ChannelId id) => _of(
    (#outgoing, id),
    (s) => outgoingTexts(s, id),
    inputs: (s) => [s.outgoing],
    isSame: sameList,
  );

  /// The requests of the conversation that wait, the oldest first.
  Slice<List<BotRequestId>> requests(ChannelId id) => _of(
    (#requests, id),
    (s) => [
      for (final r in s.requests)
        if (r.channelId == id) r.requestId,
    ],
    inputs: (s) => [s.requests],
    isSame: sameList,
  );
  Slice<RequestView> request(BotRequestId id) => _of(
    (#request, id),
    (s) => (
      summary: s.requests.find((r) => r.requestId == id),
      read: (s.details[id] ?? s.fadedDetails[id])?.request,
      isFresh: s.details.containsKey(id),
      refusal: s.requestRefusals[id],
      answer: s.answers[id],
    ),
    inputs: (s) => [
      s.requests,
      s.details,
      s.fadedDetails,
      s.requestRefusals,
      s.answers,
    ],
  );

  /// The lines of the requests that ended, by the message each goes after; null: before them all.
  Slice<Map<MessageId?, List<EndedLine>>> ended(ChannelId id) => _of(
    (#ended, id),
    (s) => endedLines(s, id),
    inputs: (s) => [
      shownHistory(s, id)?.order,
      s.ended,
      s.endedPages[id],
      s.requests,
    ],
    isSame: _sameLines,
  );

  /// Since when the bot of a conversation is silent after the owner wrote, by the service's clock.
  Slice<int?> silentSinceOf(ChannelId id) => _of((#silent, id), (s) {
    final channel = channelById(s, id);
    final bot = channel == null ? null : directBot(s, channel);
    return bot == null ? null : silentSince(s, bot, id);
  });

  // Tasks

  /// The service tells of tasks: there is a list of them, and a way to it.
  Slice<bool> get offersTasks => _of(#offersTasks, hasTasks);
  Slice<TaskView> task(TaskId id) => _of(
    (#task, id),
    (s) => (
      task: s.tasks[id],
      request: s.tasks.requests[id],
      refusal: s.tasks.refusals[id],
      cancel: s.tasks.cancels[id],
    ),
  );

  /// Those that did not end.
  Slice<TaskList> get openTasks => _of(#openTasks, (s) => s.tasks.openList);

  /// Those that ended, of one bot or of all.
  Slice<TaskList> endedTasks([BotId? of]) =>
      _of((#endedTasks, of), (s) => s.tasks.endedList(of));

  /// Those of a conversation that did not end.
  Slice<List<Task>> tasksIn(ChannelId id) =>
      _of((#tasksIn, id), (s) => s.tasks.openIn(id), isSame: sameList);

  /// The lines of the tasks of a conversation that ended, by the message each goes after; null: before
  /// them all.
  Slice<Map<MessageId?, List<Task>>> taskEnds(ChannelId id) => _of(
    (#taskEnds, id),
    (s) => taskLines(s, id),
    inputs: (s) => [shownHistory(s, id)?.order, s.tasks],
    isSame: _sameLines,
  );

  // Routines

  /// The service has routines: there is a list of them, and a way to it.
  Slice<bool> get offersRoutines => _of(#offersRoutines, hasRoutines);

  // What the app tells the owner

  Slice<AwayNotice?> get away => _of(#away, (s) => s.away);

  /// What there is to tell of devices, updates and folders, in order.
  Slice<List<Notice>> get notices => _of(
    #notices,
    noticeQueue,
    inputs: (s) => [
      s.devices,
      s.clientId,
      s.pending,
      s.bots,
      s.removedBots,
      s.removedNotices,
      s.folderNotices,
      s.noticesRefused,
      s.update,
      s.routines,
      s.abilities,
      s.serviceVersion,
    ],
    isSame: (a, b) => a.isEmpty && b.isEmpty,
  );

  // Updates

  /// All that is known of the version that runs, and of a newer one. [updatePage] says what the page
  /// of updates shows of it.
  Slice<HeldUpdate> get update => _of(#update, (s) => s.update);

  /// The service updates from the app: there is a page of updates, and a way to it.
  Slice<bool> get hasUpdates => _of(#canUpdate, canUpdate);
  Slice<List<UpdatePress>> get presses => _of(
    #updatePresses,
    updatePresses,
    inputs: (s) => [s.update, s.abilities, s.serviceVersion],
    isSame: sameList,
  );

  /// The service said that it changes its version, and is not back: that is why there is no
  /// connection, or why it does not answer.
  Slice<bool> get isChangingVersion => _of(#changing, isChanging);

  /// Another version runs than when this app read its first state, and the service is there to give a
  /// new page. For an app that the service gives, as the web build: it then asks
  /// `client.mayLoadAgain`.
  Slice<bool> get hasNewPage => _of(#newPage, rules.hasNewPage);

  // Devices

  /// Null when the service tells none.
  Slice<List<Device>?> get devices =>
      _of(#devices, (s) => s.devices, isSame: sameList);
  Slice<ClientId?> get clientId => _of(#clientId, (s) => s.clientId);
  Slice<ActStatus?> deviceRemoval(ClientId id) =>
      _of((#deviceRemoval, id), (s) => s.removals[id]);
  Slice<Aftermath?> get aftermathOfRemoval => _of(
    #aftermath,
    (s) => aftermath(s.devices ?? const [], s.removed, s.clientId),
    inputs: (s) => [s.devices, s.removed, s.clientId],
  );
  Slice<DeviceLink?> get link => _of(#link, (s) => s.link);

  // A bot or a channel the owner makes, changes or removes

  Slice<BotDraft?> get draft => _of(#draft, (s) => s.draft);
  Slice<Making?> get making => _of(#making, (s) => s.making);
  Slice<EditView?> get edit => _of(
    #edit,
    (s) {
      final edit = s.edit;
      final edited = edit == null ? null : editedOf(s, edit);
      return edited == null
          ? null
          : (
              edited: edited,
              isChanged: !changesOf(s, edit!).isEmpty,
              wrong: wrongInEdit(s, edit),
            );
    },
    inputs: (s) => [s.edit, s.bots, s.channels, s.spaces, s.settings, s.space],
  );
  Slice<SettingsRead?> settings(BotId id) =>
      _of((#settings, id), (s) => s.settings[id]);
  Slice<Saving?> saving(BotId id) => _of((#saving, id), (s) => s.savings[id]);
  Slice<Pausing?> pause(BotId id) => _of((#pause, id), (s) => s.pauses[id]);
  Slice<ActStatus?> botRemoval(BotId id) =>
      _of((#botRemoval, id), (s) => s.botRemovals[id]);
  Slice<Map<FolderPath, FolderList>> get folders =>
      _of(#folders, (s) => s.folders);
  Slice<ChannelDraft?> get channelDraft =>
      _of(#channelDraft, (s) => s.channelDraft);

  /// What the owner asked of a channel last. Null: of the one that is being made.
  Slice<ChannelAct?> channelAct(ChannelId? id) =>
      _of((#channelAct, id), (s) => s.channelActs[id]);
}

HomeRow? _homeRow(ClientState s, HomeRowId id) {
  final (:channelId, :botId) = id;
  final channel = talkIn(s, channelId);
  if (channel == null) return null;
  final bot = botId == null ? null : writerIn(s, botId);
  final asked = [
    for (final r in s.requests)
      if (r.channelId == channelId && r.botId == botId) r,
  ];
  final author = channel.lastMessage?.author;
  final own = botId == null ? null : botById(s, botId);
  return (
    channel: channel,
    bot: bot,
    isRemoved: channelById(s, channelId) == null,
    request: asked.firstOrNull,
    requests: asked.length,
    answer: s.answers[asked.firstOrNull?.requestId],
    lastWriter: channel.name != null && author is BotAuthor
        ? writerIn(s, author.botId)
        : null,
    hasMenu: own != null && hasRowMenu(s, own),
  );
}

bool _sameLines<T>(Map<MessageId?, List<T>> a, Map<MessageId?, List<T>> b) =>
    a.length == b.length && a.entries.every((e) => sameList(e.value, b[e.key]));
