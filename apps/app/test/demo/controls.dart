import 'package:app/app.dart';
import 'package:app/platform/device.dart';
import 'package:app/store/select.dart';
import 'package:app/theme/theme.dart';
import 'package:app/ui/answer.dart';
import 'package:app/ui/bot_text.dart';
import 'package:app/ui/card.dart';
import 'package:app/ui/confirm.dart';
import 'package:app/ui/fold.dart';
import 'package:app/ui/icon.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/ui/notice.dart';
import 'package:app/ui/page_buttons.dart';
import 'package:app/ui/picks.dart';
import 'package:app/ui/rows.dart';
import 'package:app/ui/selectable.dart';
import 'package:app/ui/strip.dart';
import 'package:app/ui/time_left.dart';
import 'package:app/ui/toast.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart' hide Notice;
import 'package:foldbots_client/testing.dart';

import '../kit.dart';
import 'every_mark.dart';

/// Every shared control on one page, to look at: `--dart-define=scene=controls`.
class ControlsDemo extends StatefulWidget {
  const ControlsDemo({required this.device, super.key});
  final ThisDevice device;

  @override
  State<ControlsDemo> createState() => _ControlsDemoState();
}

class _ControlsDemoState extends State<ControlsDemo> {
  late final _themes = ThemeStore(widget.device);
  final _toaster = Toaster();
  final _client = FakeClient(space([bot('Nina')]).copyWith(status: ConnectionStatus.offline));

  @override
  void dispose() {
    _themes.dispose();
    _toaster.dispose();
    super.dispose();
  }

  Message _message(String text, {bool writing = false}) => Message(
    messageId: const MessageId('m-1'),
    channelId: talkWith('Nina'),
    author: BotAuthor(botId: botNamed('Nina')),
    sentAt: minutesBefore(1),
    text: text,
    attachments: const [],
    state: writing ? MessageStateKnown.writing : MessageStateKnown.complete,
  );

  @override
  Widget build(BuildContext context) => WidgetsApp(
    color: _themes.now.color.top,
    debugShowCheckedModeBanner: false,
    builder: (context, _) => Themed(
      store: _themes,
      child: ClientScope(
        client: _client,
        child: DeviceScope(
          device: widget.device,
          child: ToastLayer(
            toaster: _toaster,
            child: Overlay.wrap(
              child: Builder(
                builder: (context) => ColoredBox(
                  color: context.talk.background,
                  child: ScrollConfiguration(
                    behavior: const AppScrolls(),
                    child: SelectableWords(
                      child: SingleChildScrollView(
                        child: Center(
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: Sizes.column),
                            child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: _all(context)),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );

  List<Widget> _all(BuildContext context) {
    final talk = context.talk;
    Widget balloon(Message message) => Padding(
      padding: const EdgeInsets.fromLTRB(16, 0, 60, 12),
      child: Align(
        alignment: Alignment.centerLeft,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: Sizes.balloonMax),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: talk.balloon,
              borderRadius: const BorderRadius.all(Radius.circular(Sizes.balloonRadius))
                  .copyWith(topLeft: const Radius.circular(Sizes.balloonCorner)),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
              child: MessageText(
                message,
                after: Text('10:02', style: TextStyles.note.copyWith(color: talk.support)),
              ),
            ),
          ),
        ),
      ),
    );
    return [
      const ConnectionBanner(),
      Strip(
        label: 'Aviso',
        about: 'a',
        says: 'Entrou um aparelho novo: Firefox no Linux',
        under: 'Hoje, 10:26',
        answers: [(says: 'Fui eu', onPress: () {}), (says: 'Não fui eu', onPress: () {})],
      ),
      const SizedBox(height: 12),
      balloon(_message(everyMark)),
      balloon(
        _message('Um texto **sem fim\n\n| Nome | Onde |\n|---|---|\n| Lume | [guia](https://lume.example/guia) |'),
      ),
      balloon(_message('Escrevendo com `código aber', writing: true)),
      Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16),
        child: PaperCard(
          icon: Pic.stop,
          head: 'Remover o bot',
          says: 'Remover a Nina deste espaço?',
          aside: const Text('10:26'),
          children: [
            const SizedBox(height: 14),
            const CopyBox(text: 'https://machine.example-tailnet.ts.net/pair', copied: 'Link copiado'),
            const SizedBox(height: 14),
            const Trouble('Não deu para chegar ao serviço.'),
            const SizedBox(height: 14),
            Answers(
              children: [
                AnswerButton('Continuar', strong: true, onPress: () {}),
                AnswerButton('Agora não', onPress: () {}),
                AnswerButton('Sem escolha', disabled: true, onPress: () {}),
              ],
            ),
            const SizedBox(height: 14),
            Confirm(of: 'Nina', says: 'Remover', does: 'A conversa sai de todos os aparelhos.', onConfirm: () {}),
            const SizedBox(height: 14),
            const Dots(),
          ],
        ),
      ),
      const SizedBox(height: 24),
      _PageControls(until: _client.clock() + 200000),
    ];
  }
}

/// What the pages that make and change things are made of.
class _PageControls extends StatefulWidget {
  const _PageControls({required this.until});
  final int until;

  @override
  State<_PageControls> createState() => _PageControlsState();
}

class _PageControlsState extends State<_PageControls> {
  late final int _until = widget.until;
  String _name = 'Íris, a que cuida das plantas';
  String _channel = '';
  bool _open = true;
  int _pick = 1;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 22),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 15,
          children: [
            LineField(
              label: 'Nome',
              value: _name,
              max: 40,
              near: 10,
              onChanged: (name) => setState(() => _name = name),
              onEnter: () {},
            ),
            LineField(
              label: 'Nome do canal',
              prefix: '#',
              placeholder: 'geral',
              value: _channel,
              onChanged: (channel) => setState(() => _channel = channel),
              onEnter: () {},
            ),
            LineField(label: 'Função', value: 'jardim', wrong: 'Já existe', onChanged: (_) {}, onEnter: () {}),
          ],
        ),
      ),
      SheetRows(
        children: [
          PlateRow(icon: Pic.phone, name: 'Aparelhos', says: const Text('3 aparelhos'), onPress: () {}),
          PlateRow(icon: Pic.theme, name: 'Aparência', says: const Text('Escuro'), selected: true, onPress: () {}),
          Fold(
            icon: Pic.strength,
            name: 'Força',
            says: const Text('Mais forte'),
            open: _open,
            onToggle: () => setState(() => _open = !_open),
            child: Picks<int>(
              label: 'Força',
              value: _pick,
              picks: const [
                Pick(value: 1, name: 'Mais forte', says: 'Pensa mais antes de responder'),
                Pick(value: 2, name: 'Mais rápido', says: 'Responde antes'),
                Pick(value: 3, name: 'Outro', says: 'Outra coisa', locked: 'Ainda não dá para escolher.'),
              ],
              onPick: (pick) => setState(() => _pick = pick),
            ),
          ),
          Fold(icon: Pic.folder, name: 'Pasta', locked: true, open: false, onToggle: () {}, child: const SizedBox()),
        ],
      ),
      Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 8,
          children: [
            MainButton('Criar', onPress: () {}),
            MainButton('Falta o nome', faint: true, onPress: () {}),
            MainButton('Entrando', busy: true, onPress: () {}),
            const MainFace('Remover mesmo?', look: MainLook.asks),
            CountDown(
              until: _until,
              builder: (context, left) =>
                  MainButton('Ver o link ${left?.seconds}', before: TimeRing(left?.part ?? 0), onPress: () {}),
            ),
            QuietButton('Descartar', onPress: () {}),
          ],
        ),
      ),
    ],
  );
}
