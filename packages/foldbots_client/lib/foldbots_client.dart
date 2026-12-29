/// The FoldBots client in pure Dart: the connection to the central service, the state, and the
/// owner's commands. See the README for how a screen uses it.
library;

export 'package:foldbots_client_contract/foldbots_client_contract.dart';

export 'src/address.dart';
export 'src/bots.dart'
    hide
        decodeKept,
        decodeKeptChannel,
        encodeKept,
        encodeKeptChannel,
        KeptAsked,
        KeptDraft,
        Random,
        madeBy,
        makeCommand,
        newDraft;
export 'src/channels.dart'
    hide askedDraft, channelCommand, channelDraft, channelMadeBy, followed;
export 'src/client.dart' hide DrivenClient;
export 'src/credential.dart';
export 'src/devices.dart'
    hide afterLinkAsked, LinkAnswer, keptNotes, readRemoved, writeRemoved;
export 'src/edit_bot.dart'
    hide
        AsAsked,
        canSave,
        changesAsked,
        editCommand,
        isAsAsked,
        leftAfter,
        settingsAfter;
export 'src/entry.dart'
    hide
        canPass,
        judgePair,
        judgeSession,
        pairBody,
        ServiceDoor,
        sessionBody,
        Verdict,
        VerdictIn,
        VerdictOpen,
        VerdictRefused;
export 'src/files.dart' hide FileShelf;
export 'src/folders.dart';
export 'src/history.dart' hide ChangedMessage;
export 'src/notices.dart';
export 'src/platform_io.dart'
    if (dart.library.js_interop) 'src/platform_web.dart';
export 'src/qr.dart';
export 'src/read.dart';
export 'src/routines.dart'
    show
        HeldRoutines,
        HeldRuns,
        RoutineAct,
        RoutineList,
        RoutinePages,
        hasRoutines,
        isRunOpen,
        lostPlace,
        openRunOf;
export 'src/slices.dart';
export 'src/state.dart';
export 'src/status.dart';
export 'src/store.dart' show Slice;
export 'src/tasks.dart'
    show
        HeldTasks,
        TaskList,
        TaskPages,
        hasTasks,
        isTaskOpen,
        stepNow,
        stepsDone,
        taskLines,
        waitsForOwner;
export 'src/text.dart' show codePoints, textMax;
export 'src/transport.dart';
export 'src/update.dart'
    hide
        endToTell,
        lookedJustNow,
        readSeen,
        runsOf,
        withAsked,
        withSeen,
        withUpdate,
        withUpdateRefused,
        writeSeen;
