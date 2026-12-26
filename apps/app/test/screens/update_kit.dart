import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../kit.dart';

/// The examples of the updates, by the names that `apps/web/mock/update.ts` gives them. Made up.

/// 28 December 2026, 14:21, by the clock of this device.
final updateNow = DateTime(2026, 12, 28, 14, 21);

Timestamp _at(DateTime at) => Timestamp(at.toUtc().toIso8601String());
Timestamp _ago(int minutes) => _at(updateNow.subtract(Duration(minutes: minutes)));
final _made = _at(DateTime(2026, 12, 23, 10));
final _newer = _at(DateTime(2026, 12, 28, 11, 40));

const me = UpdateDevice(clientId: ClientId('me'), deviceName: 'Celular');
const notebook = UpdateDevice(clientId: ClientId('device-Notebook'), deviceName: 'Notebook');

/// The version that runs now, and the one offered, which runs after the update.
const versionNow = RunningVersionId('version-1');
const versionThen = RunningVersionId('version-2');
const runOfUpdate = UpdateRunId('run-1');

UpdateOffer offerOf({
  List<String> changes = const ['A conversa abre no ponto em que você parou de ler.'],
  int more = 0,
  NeedsComputer? needs,
  String id = 'offer-1',
}) =>
    UpdateOffer(offerId: UpdateOfferId(id), madeAt: _newer, changes: changes, moreChanges: more, needsComputer: needs);

UpdateRun runBy(UpdateDevice? by) => UpdateRun(runId: runOfUpdate, by: by, at: _ago(1));

EndedUpdate _ended(UpdateResult result, {UpdateProblem? problem, UpdateDevice? by = me}) =>
    EndedUpdate(run: runBy(by), offerId: const UpdateOfferId('offer-1'), result: result, problem: problem, at: _ago(0));

HeldUpdate held({
  UpdatePhase phase = UpdatePhaseKnown.idle,
  UpdateDevice? by = me,
  bool runs = false,
  UpdateLook? look,
  bool looked = true,
  UpdateOffer? offer,
  EndedUpdate? last,
  LeftUpdate? left,
  bool isLate = false,
  RunningVersionId version = versionNow,
  Timestamp? madeAt,
  bool hasArrived = false,
  List<UpdateNotice> notices = const [],
}) => HeldUpdate(
  first: versionNow,
  // Looked for a moment ago, so that the page asks for nothing as it opens.
  lookedAt: looked ? 0 : null,
  isLate: isLate,
  hasArrived: hasArrived,
  now: Update(
    running: RunningVersion(versionId: version, madeAt: madeAt ?? _made),
    phase: phase,
    since: _ago(1),
    run: runs || phase != UpdatePhaseKnown.idle && phase != UpdatePhaseKnown.looking ? runBy(by) : null,
    look: looked ? look ?? UpdateLook(at: _ago(3), failed: false) : null,
    offer: offer,
    last: last,
    left: left,
    notices: notices,
  ),
);

final _failedLook = UpdateLook(at: _ago(3), failed: true);
HeldUpdate _failed(UpdateProblem problem) => held(
  offer: offerOf(),
  last: _ended(UpdateResultKnown.failed, problem: problem),
);

/// Each state by its name.
final Map<String, HeldUpdate Function()> updates = {
  'looking': () => held(phase: UpdatePhaseKnown.looking),
  'current': held,
  'neverLooked': () => held(looked: false),
  'noAnswer': () => held(look: _failedLook),
  'offer': () => held(offer: offerOf()),
  'offerInternal': () => held(offer: offerOf(changes: const [])),
  'offerFive': () => held(
    offer: offerOf(
      changes: const [
        'Um bot em pausa volta mais rápido.',
        'A busca encontra palavras sem acento.',
        'O nome do canal cabe inteiro no alto da conversa.',
        'Um link longo não sai mais da tela.',
        'Os avisos de pasta dizem qual aparelho os fez.',
      ],
    ),
  ),
  'offerMore': () => held(offer: offerOf(more: 4)),
  'offerOneMore': () => held(offer: offerOf(more: 1)),
  'offerSameDay': () => held(offer: offerOf(), madeAt: _at(DateTime(2026, 12, 28, 9, 5))),
  'offerOld': () => held(offer: offerOf(), look: _failedLook),
  'fetching': () => held(phase: UpdatePhaseKnown.fetching, offer: offerOf()),
  'building': () => held(phase: UpdatePhaseKnown.building, offer: offerOf()),
  'otherBuilding': () => held(phase: UpdatePhaseKnown.building, offer: offerOf(), by: notebook),
  'atComputer': () => held(phase: UpdatePhaseKnown.building, offer: offerOf(), by: null),
  'leaving': () => held(phase: UpdatePhaseKnown.leaving, offer: offerOf()),
  'left': () => held(
    offer: offerOf(),
    left: LeftUpdate(run: runBy(me), by: me, at: _ago(1)),
  ),
  'leftElsewhere': () => held(
    offer: offerOf(),
    left: LeftUpdate(run: runBy(me), by: notebook, at: _ago(1)),
  ),
  'changing': () => held(phase: UpdatePhaseKnown.changing, offer: offerOf()),
  'late': () => held(phase: UpdatePhaseKnown.changing, offer: offerOf(), isLate: true),
  'unknownPhase': () => held(phase: const UpdatePhaseUnknown('polishing'), offer: offerOf()),
  'done': () => held(
    version: versionThen,
    madeAt: _newer,
    last: _ended(UpdateResultKnown.updated),
    hasArrived: true,
  ).copyWith(first: versionThen),
  'failedNoRoom': () => _failed(UpdateProblemKnown.noRoom),
  'failedNetworkLost': () => _failed(UpdateProblemKnown.networkLost),
  'failedCannotBuild': () => _failed(UpdateProblemKnown.cannotBuild),
  'failedInterrupted': () => _failed(UpdateProblemKnown.interrupted),
  'failedUnknown': () => _failed(const UpdateProblemUnknown('sunspots')),
  'historyChanged': () => _failed(UpdateProblemKnown.historyChanged),
  'failedThreeTimes': () => held(offer: offerOf(needs: NeedsComputerKnown.failedThreeTimes)),
  'computer': () => held(offer: offerOf(needs: NeedsComputerKnown.needsAnswer)),
  'wentBack': () => held(last: _ended(UpdateResultKnown.wentBack)),
  'ended': () => held(last: _ended(const UpdateResultUnknown('merged'))),
};

/// The space on [update], for the device called "Celular".
ClientState updating(HeldUpdate update, {List<Bot>? bots, List<Device>? devices}) =>
    space(bots ?? [bot('Bento'), bot('Pipa', color: BotColorKnown.values[2])])
        .copyWith(clientId: (const ClientId('me'),), devices: (devices ?? const [],), update: update);

/// The client on the state called [name].
FakeClient updateClient(String name) => FakeClient(updating(updates[name]!()));
