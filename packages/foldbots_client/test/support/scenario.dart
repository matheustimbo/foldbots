// The spaces that the tests of the client start from.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import 'service.dart';

const bento = BotId('bot-bento');
const coral = BotId('bot-coral');
const bentoTalk = ChannelId('talk-bento');
const coralTalk = ChannelId('talk-coral');

const pending = BotRequestId('request-pending');
const access = BotRequestId('request-access');
const labels = BotRequestId('request-labels');
const newKind = BotRequestId('request-of-a-new-kind');

Timestamp ago({required int minutes}) =>
    stamp(serviceStart.subtract(Duration(minutes: minutes)));

const listCommand = RunCommand(
  command: CommandLine('ls'),
  directory: null,
  destination: [],
);

final _pending = aRequest(
  pending.value,
  channel: bentoTalk.value,
  bot: bento.value,
  openedAt: ago(minutes: 5),
);

final _bentoSaid = [
  for (final (i, text) in [
    'Good morning',
    'It failed',
    'And now',
    'Done',
  ].indexed)
    aMessage(
      'message-bento-$i',
      channel: bentoTalk.value,
      bot: bento.value,
      text: text,
      sentAt: ago(minutes: 60 - i),
    ),
];

/// Three pages of them, one each hour.
final _coralSaid = [
  for (var i = 0; i < 40; i++)
    aMessage(
      'message-coral-$i',
      channel: coralTalk.value,
      bot: coral.value,
      text: 'Coral $i',
      sentAt: ago(minutes: 60 * (40 - i)),
    ),
];

final _bots = [aBot(bento.value), aBot(coral.value)];
final _channels = [
  aChannel(
    bentoTalk.value,
    bots: [bento.value],
    unread: 4,
    last: _bentoSaid.last,
  ),
  aChannel(coralTalk.value, bots: [coral.value], last: _coralSaid.last),
];
final _away = AwayNotice(
  since: ago(minutes: 600),
  counts: const [],
  dismissed: false,
);

/// The owner was away: a few unread messages, one request, and the notice.
Seed awaySpace({List<Device>? devices, List<BotRequest>? requests}) => (
  bots: _bots,
  channels: _channels,
  messages: [..._coralSaid, ..._bentoSaid],
  requests: requests ?? [_pending],
  away: _away,
  devices: devices,
);

/// Requests of four kinds, one of which this build does not know.
Seed requestsSpace() => awaySpace(
  requests: [
    _pending,
    aRequest(
      access.value,
      channel: coralTalk.value,
      bot: coral.value,
      openedAt: ago(minutes: 4),
      detail: const AppAccess(
        app: ClaimedName('Calendar'),
        action: ClaimedAction('Read the events'),
      ),
      refusals: const [
        RefusalKnown.deny,
        RefusalKnown.denyWithNote,
        RefusalKnown.cancelTask,
      ],
    ),
    aRequest(
      labels.value,
      channel: coralTalk.value,
      bot: coral.value,
      openedAt: ago(minutes: 3),
      detail: const Questions(
        questions: [
          Question(
            header: 'Labels',
            prompt: 'Which labels?',
            options: [
              QuestionOption(label: 'bug', description: ''),
              QuestionOption(label: 'docs', description: ''),
            ],
            multiple: true,
            ownWords: true,
            required_: true,
          ),
        ],
      ),
      approvals: const [ApprovalKnown.reply],
      refusals: const [RefusalKnown.dismiss],
    ),
    aRequest(
      newKind.value,
      channel: coralTalk.value,
      bot: coral.value,
      openedAt: ago(minutes: 2),
      detail: const RequestDetailUnknown({'kind': 'teleport'}),
      approvals: const [ApprovalKnown.approveOnce],
      refusals: const [RefusalKnown.deny],
    ),
  ],
);
