// What the screens need, through the public library alone: this file imports nothing of `src`. It
// names what the React app's screens take from their `core`, so a name that is hidden fails here.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

Device _device(String id, {String? by}) => Device(
  clientId: ClientId(id),
  name: id,
  addedAt: const Timestamp('2026-12-24T10:00:00Z'),
  lastSeenAt: const Timestamp('2026-12-24T10:00:00Z'),
  way: DeviceWayKnown.network,
  noticed: true,
  addedBy: by == null ? null : ClientId(by),
);

void main() {
  test('a page tells what a removal takes with it', () {
    final devices = [
      _device('office'),
      _device('phone', by: 'office'),
      _device('tv', by: 'phone'),
    ];
    expect(letInBy(devices, const ClientId('office'), const []), [devices[1]]);
  });

  test('each screen reaches what it takes from the core', () {
    const functions = <String, List<Function>>{
      'the bots': [
        canMakeBots,
        drawnLook,
        emptyFields,
        expectedFolderName,
        fullOf,
        goOn,
        isGiven,
        nameHolder,
        sameName,
        spokenInDraft,
        stepsLeft,
        tidy,
        wrongWith,
      ],
      'the folders': [
        above,
        inside,
        lastName,
        nameFolder,
        namesIn,
        placeOf,
        readWritten,
      ],
      'the channels': [
        botsFor,
        canMakeChannels,
        channelNamed,
        editable,
        isChannelChanged,
        isFull,
        missingIn,
        toggled,
      ],
      'the devices': [
        aftermath,
        authorOf,
        byAuthor,
        byLastUse,
        deviceKind,
        isOwnName,
        letInBy,
        linkAt,
        newcomers,
        qrSquare,
      ],
      'the page of a bot': [
        changesOf,
        editedOf,
        hasBotEdit,
        hasEditPage,
        hasRowMenu,
        isAtWork,
        isInAir,
        isWithoutFolder,
        mayEdit,
        mayMove,
        mayPause,
        mayRemove,
        silentSince,
        waitsIn,
        wrongInEdit,
      ],
      'a conversation': [
        botById,
        channelById,
        codePoints,
        endedLines,
        hasUnsentText,
        isRetryable,
        offeredAnswers,
        offers,
        outgoingTexts,
        removedIn,
        shownHistory,
      ],
      'the notices': [noticeQueue, ofAnother],
      'the way in': [
        httpDoor,
        readPairingLink,
        serviceAddress,
        takeLink,
        webSocketTransport,
      ],
    };
    const bounds = [
      answerGuardMs,
      channelBotsMax,
      channelBotsMin,
      channelNameMax,
      deviceNameMax,
      jobMax,
      nameMax,
      qrMargin,
      silentMs,
      textMax,
    ];
    const types = [
      ActStatus,
      Aftermath,
      Answer,
      BotChanges,
      BotDraft,
      BotEdit,
      ChannelAct,
      ChannelDraft,
      Choice,
      DeviceAuthor,
      DeviceLink,
      Door,
      Edited,
      EndedLine,
      Entry,
      FolderPick,
      FolderTrouble,
      HeldNotice,
      Making,
      Notice,
      OutgoingText,
      Place,
      Placed,
      Reason,
      RemovedDevice,
      RequestDetailRead,
      Saving,
      Work,
      Written,
      Wrong,
    ];
    expect(functions.values, everyElement(isNotEmpty));
    expect(bounds, everyElement(isPositive));
    expect(types.toSet(), hasLength(types.length));
    expect([firstLook, botsFolder, homeFolder], everyElement(isNotNull));
  });
}
