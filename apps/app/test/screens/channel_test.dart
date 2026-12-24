import 'dart:ui' show CheckedState, SemanticsValidationResult, Tristate;

import 'package:app/app.dart';
import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/channel/channel_arrived.dart';
import 'package:app/screens/channel/channel_screen.dart';
import 'package:app/screens/home/home_list.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/shell/shell.dart';
import 'package:app/ui/aloud.dart';
import 'package:app/ui/asking.dart';
import 'package:app/ui/avatar.dart';
import 'package:app/ui/channel_faces.dart';

import 'package:app/ui/page_frame.dart';
import 'package:app/ui/press.dart';
import 'package:app/words/words.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import 'channel_kit.dart';

/// The app on [client], where [history] is.
Future<void> showOn(WidgetTester tester, FakeClient client, MemoryHistory history) async {
  resize(tester, phone);
  await tester.pumpWidget(FoldBotsApp(client: client, history: history, device: TestDevice()));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

/// The pages of a channel, as `channel-page.test.tsx` holds them for the React app: making one, changing it, removing
/// it, what stops them, and what is there against a service that has no channels to make.
void main() {
  setUpAll(loadFonts);
  late FakeClient client;
  late MemoryHistory history;

  Future<void> open(WidgetTester tester, String at, {ClientState? state, Size size = phone, double scale = 1}) async {
    client = FakeClient(state ?? lume());
    history = await showApp(tester, client: client, at: at, size: size, textScale: scale);
  }

  String plain(String text) => text.replaceAll(RegExp('[\u2068\u2069]'), '').replaceAll('\u00a0', ' ');
  Finder says(Pattern text) => find.byWidgetPredicate(
    (widget) => widget is Text && plain(widget.data ?? widget.textSpan!.toPlainText()).contains(text),
  );
  void sees(Pattern text) => expect(says(text), findsWidgets, reason: '$text');
  void seesNot(Pattern text) => expect(says(text), findsNothing, reason: '$text');

  /// Two frames, and what an animation of the page takes. The dots of something that goes on never settle.
  Future<void> settle(WidgetTester tester) async {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pump(const Duration(milliseconds: 300));
  }

  /// The box of a bot on the page. The list beside it has the same bots.
  Finder member(String name) =>
      find.descendant(of: find.byType(ChannelScreen), matching: find.bySemanticsLabel(RegExp('^(.*, )?$name\$')));
  final field = find.byType(EditableText);
  String written(WidgetTester tester) => tester.widget<EditableText>(field).controller.text;
  bool writing(WidgetTester tester) => tester.widget<EditableText>(field).focusNode.hasFocus;
  Future<void> press(WidgetTester tester, Pattern text) async {
    final button = says(text).last;
    // A button that asks stops asking when the page moves under it, as it does for the owner.
    if (button.hitTestable().evaluate().isEmpty) {
      await tester.ensureVisible(button);
      await tester.pump();
    }
    await tester.tap(button);
    await settle(tester);
  }

  Future<void> back(WidgetTester tester) async {
    await tester.tap(find.bySemanticsLabel(t.newBot.back));
    await settle(tester);
  }

  Future<void> write(WidgetTester tester, String text) async {
    await tester.ensureVisible(field);
    await tester.enterText(field, text);
    await settle(tester);
  }

  Future<void> toggle(WidgetTester tester, String name) async {
    await tester.ensureVisible(member(name));
    await tester.pump();
    await tester.tap(member(name));
    await tester.pump();
  }

  Future<void> pick(WidgetTester tester, int n) async {
    for (final name in byJob.take(n)) {
      await toggle(tester, name);
    }
  }

  bool isIn(WidgetTester tester, String name) =>
      tester.getSemantics(member(name)).flagsCollection.isChecked == CheckedState.isTrue;
  bool isOff(WidgetTester tester, String name) =>
      tester.getSemantics(member(name)).flagsCollection.isEnabled == Tristate.isFalse;

  Future<void> escape(WidgetTester tester) async {
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
  }

  /// Until the toast that is there goes, so that the next one is news.
  Future<void> hush(WidgetTester tester) => tester.pump(const Duration(seconds: 4));

  /// The question before the channel is removed, with the button that answers it.
  Future<void> ask(WidgetTester tester) async {
    await press(tester, 'Apagar o canal');
    await press(tester, 'Apagar #site');
    await tester.pump(Asking.armed);
  }

  /// The second press, on what the owner had the time to see.
  Future<void> confirm(WidgetTester tester) async {
    await tester.pump(Asking.armed);
    await press(tester, 'Confirmar: apagar');
  }

  Finder preview() => find.ancestor(of: says(RegExp('^#')).first, matching: find.byType(Row)).first;

  group('a new channel', () {
    testWidgets('says what misses, shows the row of the home, and goes to the channel', (tester) async {
      await open(tester, newChannel);
      sees('Novo canal');
      sees('#nome');
      sees('Ninguém ainda');
      sees('Falta o nome e pelo menos dois bots.');
      sees('0 de 8');
      await write(tester, 'abertura');
      sees('#abertura');
      sees('Escolha pelo menos dois bots.');
      await toggle(tester, 'Oto');
      expect(find.descendant(of: preview(), matching: says(RegExp(r'^Oto$'))), findsOneWidget);
      sees('Escolha mais um bot.');
      await toggle(tester, 'Íris');
      await toggle(tester, 'Duna');
      sees('Oto, Íris e Duna');
      seesNot('Escolha mais um bot.');
      await toggle(tester, 'Bento');
      sees('Oto, Íris, Duna e mais 1');
      await press(tester, 'Criar canal');
      final asked = client.commandsOf<MakeChannel>().single;
      expect(asked.name, 'abertura');
      expect(asked.botIds, [for (final name in byJob.take(4)) botNamed(name)]);
      client.make();
      await settle(tester);
      expect(find.byType(TalkScreen), findsOneWidget);
      // Back goes to the list, and not to a page for one more.
      expect(history.hash, '#/c/made');
      await tester.tap(find.bySemanticsLabel(t.conversation.back));
      await settle(tester);
      expect(history.hash, '#/');
    });

    testWidgets('starts at the name where there is a keyboard, and not on a phone', (tester) async {
      await open(tester, '#/', size: side);
      focusIn(tester, find.byType(Press).first);
      await tester.pump();
      expect(FocusManager.instance.primaryFocus, isNot(isA<FocusScopeNode>()));
      RouterScope.of(tester.element(find.byType(Shell))).go(FixedRoute.newChannel, beside: true);
      await settle(tester);
      expect(writing(tester), defaultTargetPlatform == TargetPlatform.linux);
    }, variant: const TargetPlatformVariant({TargetPlatform.linux, TargetPlatform.android}));

    testWidgets('shows in the row of the home that its only bot is paused, or no longer is', (tester) async {
      await open(tester, newChannel);
      await toggle(tester, 'Vega');
      BotActivity face() =>
          tester.widget<Avatar>(find.descendant(of: preview(), matching: find.byType(Avatar))).bot.activity;
      for (final activity in [BotActivityKnown.paused, BotActivityKnown.idle]) {
        client.change((state) => doing(state, 'Vega', activity));
        await tester.pump();
        expect(face(), activity);
      }
    });

    testWidgets('says that it is full to a screen reader', (tester) async {
      await open(tester, newChannel);
      await pick(tester, 8);
      final said = find.byWidgetPredicate((widget) => widget is Aloud && widget.text == t.channelPage.members.full);
      expect(said, findsOneWidget);
      await toggle(tester, 'Oto');
      expect(said, findsNothing);
    });

    testWidgets('lists the bots by what they do, with none chosen', (tester) async {
      await open(tester, newChannel);
      final tops = [for (final name in byJob) tester.getTopLeft(member(name)).dy];
      expect(tops, [...tops]..sort());
      expect(byJob.any((name) => isIn(tester, name)), isFalse);
    });

    testWidgets('takes eight bots, says so, and gives room again when one leaves', (tester) async {
      await open(tester, newChannel);
      await pick(tester, 8);
      sees('8 de 8');
      sees('São oito bots, o máximo. Para colocar outro, tire um.');
      final others = byJob.skip(8);
      expect(others.every((name) => isOff(tester, name)), isTrue);
      expect(isOff(tester, 'Oto'), isFalse);
      await toggle(tester, 'Coral');
      expect(isIn(tester, 'Coral'), isFalse);
      await toggle(tester, 'Oto');
      seesNot('São oito bots, o máximo.');
      expect(others.any((name) => isOff(tester, name)), isFalse);
    });

    testWidgets('is not made while something misses: the button says what, and asks the service nothing', (
      tester,
    ) async {
      await open(tester, newChannel);
      await press(tester, 'Criar canal');
      sees('Escreva um nome.');
      expect(writing(tester), isTrue);
      await write(tester, 'abertura');
      seesNot('Escreva um nome.');
      await pick(tester, 1);
      expect(says('Escolha mais um bot.'), findsOneWidget);
      await press(tester, 'Criar canal');
      expect(says('Escolha mais um bot.'), findsNWidgets(2));
      expect(client.commandsOf<MakeChannel>(), isEmpty);
    });

    testWidgets('does not take the name of another channel, whatever the case and the accents', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'VERSAO');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      sees('Já existe um canal chamado #versão. Escolha outro nome.');
      expect(tester.getSemantics(field).getSemanticsData().validationResult, SemanticsValidationResult.invalid);
      expect(client.commandsOf<MakeChannel>(), isEmpty);
    });

    testWidgets('says how much of the name is left from 60 letters on, and stops at 80', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'a' * 59);
      seesNot('de 80');
      await write(tester, 'a' * 60);
      sees('60 de 80');
      await write(tester, '🙂' * 90);
      expect(written(tester), '🙂' * 80);
    });

    testWidgets('is one, however often the button is pressed, and waits with all of it as it was asked for', (
      tester,
    ) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      final button = says('Criar canal');
      await tester.tap(button);
      await tester.tap(button);
      await settle(tester);
      expect(says('Criando'), findsNWidgets(2), reason: 'under the title, and on the button');
      await tester.tap(says('Criando').last);
      await toggle(tester, 'Musgo');
      expect(tester.widget<EditableText>(field).readOnly, isTrue);
      expect([isIn(tester, 'Musgo'), isIn(tester, 'Oto')], [false, true]);
      client.make();
      await settle(tester);
      expect(find.byType(TalkScreen), findsOneWidget);
      expect(client.commandsOf<MakeChannel>(), hasLength(1));
    });

    testWidgets('goes on in an app that starts again before the answer, and is still one', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      // The next start has the state, and what was asked for with no draft.
      final again = client;
      await tester.pumpWidget(const SizedBox());
      history = MemoryHistory(newChannel);
      await showOn(tester, again, history);
      await settle(tester);
      sees('Criando');
      expect(written(tester), 'abertura');
      again.make();
      await settle(tester);
      expect(find.byType(TalkScreen), findsOneWidget);
      expect(again.commandsOf<MakeChannel>(), hasLength(1));
    });

    const kept = 'O canal não foi criado, e o que você preencheu continua aqui.';
    for (final (reason, why, what) in const [
      (
        CommandRejectionKnown.tooMany,
        'Bots e canais já somam 100, o máximo.',
        '$kept Apague um canal ou remova um bot que você não usa mais. Depois, tente de novo.',
      ),
      (CommandRejectionKnown.notFound, 'Um destes bots não está mais aqui.', kept),
      (CommandRejectionKnown.invalid, 'O serviço não aceitou o conteúdo.', kept),
      (CommandRejectionKnown.notOffered, 'Este serviço não cria nem muda canais agora.', kept),
    ]) {
      testWidgets('says what stopped it when the service answers ${reason.name}, and keeps what was filled in', (
        tester,
      ) async {
        await open(tester, newChannel);
        await write(tester, 'abertura');
        await pick(tester, 2);
        await press(tester, 'Criar canal');
        client.reject(client.idOf<MakeChannel>(), reason);
        await settle(tester);
        sees(why);
        sees(what);
        expect(written(tester), 'abertura');
        await press(tester, 'Tentar de novo');
        client.make();
        await settle(tester);
        expect(find.byType(TalkScreen), findsOneWidget);
      });
    }

    testWidgets('says at the name that it is taken when the service says so, and goes there', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      FocusManager.instance.primaryFocus?.unfocus();
      await press(tester, 'Criar canal');
      client.reject(client.idOf<MakeChannel>(), CommandRejectionKnown.nameTaken);
      await settle(tester);
      sees('Esse nome já está em uso. Escolha outro.');
      seesNot(kept);
      expect(writing(tester), isTrue);
    });

    testWidgets('a refusal comes into view on a phone, from the end of the bots', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      await tester.ensureVisible(member('Coral'));
      await tester.pump();
      await press(tester, 'Criar canal');
      client.reject(client.idOf<MakeChannel>(), CommandRejectionKnown.notFound);
      await settle(tester);
      final view = tester.getRect(find.byType(SingleChildScrollView));
      expect(view.top, lessThanOrEqualTo(tester.getTopLeft(says('Um destes bots não está mais aqui.')).dy));
    });

    testWidgets('is lost when the owner leaves the page, who hears it once, and one with nothing in it says nothing', (
      tester,
    ) async {
      await open(tester, newChannel);
      await back(tester);
      seesNot(t.channelPage.lost);
      await tester.pumpWidget(const SizedBox());
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await escape(tester);
      sees('As mudanças não foram salvas.');
      expect(history.hash, '#/');
      expect(client.state.channelDraft, isNull);
    });

    testWidgets('says why it was not made when the owner is elsewhere by then', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      await back(tester);
      seesNot(t.channelPage.lost);
      client.reject(client.idOf<MakeChannel>(), CommandRejectionKnown.nameTaken);
      await settle(tester);
      sees('#abertura não foi criado. Esse nome já está em uso. Escolha outro.');
    });

    testWidgets('was made, and is told as removed, when another device removed it before the answer came', (
      tester,
    ) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      client.reply(client.idOf<MakeChannel>(), const ChannelMade(channelId: ChannelId('made')));
      await settle(tester);
      // It is not here: the state that is on its way says whether it was removed.
      expect(history.hash, newChannel);
      seesNot('foi apagado');
      client.put(client.state.copyWith(owed: const Owed()));
      await settle(tester);
      sees('#abertura foi apagado.');
      expect(history.hash, '#/');
      expect([client.state.channelActs, client.state.channelDraft], [isEmpty, isNull]);
    });

    testWidgets('opens when the news of it was lost, and is not told as removed', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'abertura');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      client.reply(client.idOf<MakeChannel>(), const ChannelMade(channelId: ChannelId('made')));
      await settle(tester);
      client.put(
        client.state.copyWith(
          owed: const Owed(),
          channels: [
            ...client.state.channels,
            channel('made', 'abertura', ['Oto', 'Íris']),
          ],
        ),
      );
      await settle(tester);
      expect(find.byType(TalkScreen), findsOneWidget);
      seesNot('foi apagado');
    });

    testWidgets('stays on the page while it is made, also when it takes the last place', (tester) async {
      await open(tester, newChannel, size: three);
      await write(tester, 'abertura');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      client.put(crowded(client.state));
      await settle(tester);
      seesNot('Bots e canais já somam 100, o máximo.');
      expect(written(tester), 'abertura');
    });
  });

  group('what the owner asked for, and left,', () {
    const notOffered = 'Este serviço não cria nem muda canais agora.';
    Future<CommandId> asks(WidgetTester tester, Type type) async {
      switch (type) {
        case const (MakeChannel):
          await open(tester, newChannel);
          await write(tester, 'abertura');
          await pick(tester, 2);
          await press(tester, 'Criar canal');
          return client.idOf<MakeChannel>();
        case const (EditChannel):
          await open(tester, editSite);
          await write(tester, 'sites');
          await press(tester, 'Salvar');
          return client.idOf<EditChannel>();
        default:
          await open(tester, editSite);
          await ask(tester);
          await confirm(tester);
          return client.idOf<RemoveChannel>();
      }
    }

    for (final (type, reason, says) in const [
      (MakeChannel, CommandRejectionKnown.notOffered, '#abertura não foi criado. $notOffered'),
      (MakeChannel, CommandRejectionKnown.tooMany, '#abertura não foi criado. Bots e canais já somam 100, o máximo.'),
      (
        EditChannel,
        CommandRejectionKnown.invalid,
        'As mudanças de #site não foram salvas. O serviço não aceitou o conteúdo.',
      ),
      (EditChannel, CommandRejectionKnown.notOffered, 'As mudanças de #site não foram salvas. $notOffered'),
      (RemoveChannel, CommandRejectionKnown.invalid, '#site não foi apagado. O serviço não aceitou o conteúdo.'),
      (RemoveChannel, CommandRejectionKnown.notOffered, '#site não foi apagado. $notOffered'),
    ]) {
      testWidgets('is told of where they are when $type fails with ${reason.name}, once', (tester) async {
        final id = await asks(tester, type);
        await back(tester);
        seesNot(t.channelPage.lost);
        final here = history.hash;
        client.reject(id, reason);
        await settle(tester);
        sees(says);
        expect(history.hash, here);
        expect(client.state.channelActs, isEmpty, reason: 'it is told once');
      });
    }

    for (final (type, leads, says) in const [
      (MakeChannel, '#/', '#abertura não foi criado. $notOffered'),
      (EditChannel, '#/c/site', 'As mudanças de #site não foram salvas. $notOffered'),
      (RemoveChannel, '#/c/site', '#site não foi apagado. $notOffered'),
    ]) {
      testWidgets('is told of when the service has $type in the air and has no channels any more: the page goes too', (
        tester,
      ) async {
        final id = await asks(tester, type);
        client.put(client.state.copyWith(abilities: {AbilityKnown.makeBots}));
        await settle(tester);
        client.reject(id, CommandRejectionKnown.notOffered);
        await settle(tester);
        sees(says);
        expect(history.hash, leads);
        expect(find.byType(ChannelScreen), findsNothing);
        expect(client.state.channelActs, isEmpty, reason: 'it is told once');
      });
    }
  });

  group('with too few bots, or too many conversations,', () {
    testWidgets('says what a channel is with one bot in the space, and leads to a new one', (tester) async {
      await open(
        tester,
        newChannel,
        state: lume(bots: team(['Íris']), channels: const []),
      );
      sees('Um canal junta dois bots ou mais.');
      sees('Por enquanto só Íris está aqui. Crie outro bot e volte.');
      expect(field, findsNothing);
      await press(tester, 'Novo bot');
      expect(history.hash, '#/novo-bot');
    });

    testWidgets('opens the form with two', (tester) async {
      await open(
        tester,
        newChannel,
        state: lume(bots: team(['Íris', 'Pipa']), channels: const []),
      );
      expect(find.byType(Avatar), findsNWidgets(2));
      expect(field, findsOneWidget);
    });

    testWidgets('counts a hundred, and says so before the form', (tester) async {
      await open(tester, newChannel);
      client.put(crowded(client.state));
      await settle(tester);
      sees('Bots e canais já somam 100, o máximo.');
      sees('Contam os de todos os espaços. Apague um canal ou remova um bot que você não usa mais.');
      expect(field, findsNothing);
      client.removeSite();
      await settle(tester);
      expect(field, findsOneWidget);
      await escape(tester);
      expect(history.hash, '#/');
    });
  });

  group('a channel that is there', () {
    testWidgets('opens as it is, and saves only what changed', (tester) async {
      await open(tester, editSite);
      sees('Editar #site');
      sees('Você e mais 2 bots');
      seesNot('Salvar');
      await write(tester, '');
      sees('Falta o nome.');
      await write(tester, 'páginas');
      await press(tester, 'Salvar');
      sees('Salvando');
      final EditChannel(:channelId, :name, :botIds) = client.commandsOf<EditChannel>().single;
      expect([channelId, name, botIds], [site, 'páginas', null]);
      client.siteIs(name: 'páginas');
      client.accept(client.idOf<EditChannel>());
      await settle(tester);
      sees('Canal salvo.');
      expect(history.hash, '#/c/site');
      sees('#páginas');
    });

    testWidgets('goes back to what it was', (tester) async {
      await open(tester, editSite);
      await write(tester, 'sites');
      await press(tester, 'Descartar');
      sees('Voltou ao que era.');
      expect(written(tester), 'site');
      seesNot('Descartar');
    });

    testWidgets('goes back to its conversation, or to the list it was opened from', (tester) async {
      await open(tester, editSite);
      await back(tester);
      expect(history.hash, '#/c/site');
      await tester.pumpWidget(const SizedBox());
      client = FakeClient(lume());
      history = MemoryHistory()..push(editSite, cameFrom: '#/');
      await showOn(tester, client, history);
      await back(tester);
      expect([history.hash, history.length], ['#/', 1]);
    });

    testWidgets('goes to its conversation once it is saved, wherever it was opened from', (tester) async {
      client = FakeClient(lume());
      history = MemoryHistory()..push(editSite, cameFrom: '#/');
      await showOn(tester, client, history);
      await write(tester, 'sites');
      await press(tester, 'Salvar');
      client.accept(client.idOf<EditChannel>());
      await settle(tester);
      expect(history.hash, '#/c/site');
    });

    testWidgets('says why it was not saved, and keeps the change', (tester) async {
      await open(tester, editSite);
      await write(tester, 'sites');
      await press(tester, 'Salvar');
      client.reject(client.idOf<EditChannel>(), CommandRejectionKnown.invalid);
      await settle(tester);
      sees('O serviço não aceitou o conteúdo.');
      sees('As mudanças não foram salvas, e continuam aqui.');
      expect(written(tester), 'sites');
    });

    for (final (what, change, why) in [
      ('the name alone', (WidgetTester tester) => write(tester, 'sites'), 'Este canal não está mais aqui.'),
      (
        'its bots',
        (WidgetTester tester) => toggle(tester, 'Pipa'),
        'Este canal, ou um destes bots, não está mais aqui.',
      ),
    ]) {
      testWidgets('says only what is known when the service does not find it for a change of $what', (tester) async {
        await open(tester, editSite);
        await change(tester);
        await settle(tester);
        await press(tester, 'Salvar');
        client.reject(client.idOf<EditChannel>(), CommandRejectionKnown.notFound);
        await settle(tester);
        sees(why);
      });
    }

    testWidgets('has nothing to save, nor to lose, for spaces that came in its name', (tester) async {
      await open(tester, editSite, state: siteWith(lume(), name: 'site  de fora '));
      seesNot('Salvar');
      await back(tester);
      seesNot(t.channelPage.lost);
    });

    testWidgets('has a page of its own only: not of a bot, nor of a channel that is not there', (tester) async {
      for (final at in ['#/c/talk-Pipa/editar', '#/c/none/editar']) {
        await open(tester, at);
        expect(find.byType(ChannelScreen), findsNothing);
        expect(client.state.channelDraft, isNull);
        await tester.pumpWidget(const SizedBox());
      }
    });

    testWidgets('gives way when another device removes it', (tester) async {
      await open(tester, editSite);
      client.removeSite();
      await settle(tester);
      sees('#site foi apagado.');
      expect(history.hash, '#/');
    });

    testWidgets('follows what another device made of it, and keeps what the owner changed', (tester) async {
      await open(tester, editSite);
      client.siteIs(name: 'outro', bots: ['Vega', 'Pipa']);
      await settle(tester);
      sees('Editar #outro');
      expect(written(tester), 'outro');
      expect([isIn(tester, 'Pipa'), isIn(tester, 'Oto')], [true, false]);
      await write(tester, 'meu');
      client.siteIs();
      await settle(tester);
      sees('Editar #site');
      expect(written(tester), 'meu');
    });
  });

  group('removing a channel', () {
    testWidgets('says what goes and what stays, asks for a second press, and leaves the bots', (tester) async {
      await open(tester, editSite);
      await press(tester, 'Apagar o canal');
      sees('O canal e toda a conversa dele. Não dá para trazer de volta.');
      sees('Os 2 bots, com as pastas e as conversas deles com você.');
      await press(tester, 'Apagar #site');
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
      await confirm(tester);
      expect(client.commandsOf<RemoveChannel>().single.channelId, site);
      sees('Apagando');
      client.removeSite();
      client.accept(client.idOf<RemoveChannel>());
      await settle(tester);
      sees('#site foi apagado.');
      expect(history.hash, '#/');
      expect(client.state.bots, hasLength(byJob.length));
    });

    testWidgets('does nothing at a nervous double tap', (tester) async {
      await open(tester, editSite);
      await press(tester, 'Apagar o canal');
      final button = says('Apagar #site');
      await tester.ensureVisible(button);
      await tester.pump();
      final at = tester.getCenter(button);
      await tester.tapAt(at);
      await tester.pump(const Duration(milliseconds: 80));
      await tester.tapAt(at);
      await settle(tester);
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
      sees('Confirmar: apagar');
    });

    testWidgets('is taken back by the button, by Escape and by closing the row, and the page stays', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      await press(tester, 'Cancelar');
      sees('Apagar #site');
      seesNot('Cancelar');
      await press(tester, 'Apagar #site');
      await escape(tester);
      sees('Apagar #site');
      expect(history.hash, editSite);
      await press(tester, 'Apagar #site');
      await press(tester, 'Apagar o canal');
      await press(tester, 'Apagar o canal');
      sees('Apagar #site');
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
    });

    testWidgets("is taken back by the device's back, which then leaves the page", (tester) async {
      await open(tester, editSite);
      await ask(tester);
      await tester.binding.handlePopRoute();
      await settle(tester);
      sees('Apagar #site');
      expect(history.hash, editSite);
      await tester.binding.handlePopRoute();
      await settle(tester);
      expect(history.hash, '#/c/site');
    });

    testWidgets('is taken back by Escape from anywhere on the page, with what was changed and the focus as they are', (
      tester,
    ) async {
      await open(tester, editSite);
      await write(tester, 'sites');
      await ask(tester);
      tester.widget<EditableText>(field).focusNode.requestFocus();
      await settle(tester);
      await escape(tester);
      sees('Apagar #site');
      expect([history.hash, writing(tester), written(tester)], [editSite, true, 'sites']);
      await escape(tester);
      expect(history.hash, '#/c/site');
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
    });

    testWidgets('the keyboard keeps a place: with the way out gone, the focus is on the button', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      focusIn(tester, find.ancestor(of: says('Cancelar'), matching: find.byType(Press)).first);
      await tester.pump();
      await escape(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
      sees('Confirmar: apagar');
    });

    for (final (how, changes) in <(String, List<(String, List<String>)>)>[
      (
        'has another name, and then its own again',
        [
          ('outro', ['Vega', 'Oto']),
          ('site', ['Vega', 'Oto']),
        ],
      ),
      (
        'has another bot in the place of one',
        [
          ('site', ['Vega', 'Pipa']),
        ],
      ),
      (
        'has one bot more',
        [
          ('site', ['Vega', 'Oto', 'Pipa']),
        ],
      ),
    ]) {
      testWidgets('asks again when the channel $how between the two presses', (tester) async {
        await open(tester, editSite);
        await ask(tester);
        for (final (name, bots) in changes) {
          client.siteIs(name: name, bots: bots);
          await settle(tester);
        }
        seesNot('Confirmar: apagar');
        await press(tester, 'Apagar #site');
        expect(client.commandsOf<RemoveChannel>(), isEmpty);
      });
    }

    testWidgets('goes on asking when only the order of the bots is another', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      client.siteIs(bots: ['Oto', 'Vega']);
      await settle(tester);
      sees('Oto e Vega');
      sees('Confirmar: apagar');
    });

    testWidgets('is not done by a key that is held down', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
    });

    testWidgets('asks no more when its button moved, and says that nothing was done', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      client.put(client.state.copyWith(status: ConnectionStatus.offline)); // the banner comes over the page
      await settle(tester);
      sees('Apagar #site');
      seesNot('Cancelar');
      expect(find.bySemanticsLabel('Sem a confirmação, nada foi feito.'), findsOneWidget);
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
    });

    testWidgets('says that it was not removed, and how to try again', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      await confirm(tester);
      client.reject(client.idOf<RemoveChannel>(), CommandRejectionKnown.invalid);
      await settle(tester);
      sees('O canal não foi apagado. O serviço não aceitou o conteúdo.');
      await press(tester, 'Tentar de novo: apagar');
      await confirm(tester);
      expect(client.commandsOf<RemoveChannel>(), hasLength(2));
    });

    testWidgets('is not removed without a connection, and is not later either', (tester) async {
      await open(tester, editSite);
      client.put(client.state.copyWith(status: ConnectionStatus.offline));
      await settle(tester);
      sees('Sem conexão. Tentando de novo…');
      await ask(tester);
      await confirm(tester);
      sees('O canal não foi apagado. O computador do FoldBots não respondeu.');
      expect(client.commandsOf<RemoveChannel>(), isEmpty);
    });

    testWidgets('keeps the focus on its button while it waits and when it was refused', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
      final id = client.idOf<RemoveChannel>();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter); // nothing, while it waits
      await settle(tester);
      expect(client.commandsOf<RemoveChannel>(), hasLength(1));
      client.reject(id, CommandRejectionKnown.invalid);
      await settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
      sees('Confirmar: apagar');
    });

    for (final size in [phone, three]) {
      testWidgets(
        'leaves the focus on the name of the space, also when the page was opened by its address, at ${size.width}',
        (tester) async {
          await open(tester, editSite, size: size);
          client.removeSite();
          await settle(tester);
          expect(FocusManager.instance.primaryFocus?.debugLabel, 'the name of the space');
        },
        // It waits for the base: the list takes the focus only from a conversation that was opened in it
        // (`_moved` in `home_list.dart`). To be run as soon as that is in.
        skip: true,
      );
    }

    testWidgets('leaves the focus on the name of the space, on a phone where the owner came from the list', (
      tester,
    ) async {
      await open(tester, '#/');
      tester.state<HomeListState>(find.byType(HomeList)).open(site);
      await settle(tester);
      RouterScope.of(tester.element(find.byType(Shell))).go(const EditChannelRoute(site), beside: false);
      await settle(tester);
      await ask(tester);
      await confirm(tester);
      client.removeSite();
      client.accept(client.idOf<RemoveChannel>());
      await settle(tester);
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'the name of the space');
    });

    testWidgets('waits for the answer with nothing else to press', (tester) async {
      await open(tester, editSite);
      await ask(tester);
      await confirm(tester);
      final button = find.semantics
          .byLabel(t.channelPage.removing)
          .evaluate()
          .singleWhere((node) => node.flagsCollection.isButton);
      expect(button.flagsCollection.isEnabled, Tristate.isFalse);
      expect(tester.widget<EditableText>(field).readOnly, isTrue);
      await toggle(tester, 'Pipa');
      expect(isIn(tester, 'Pipa'), isFalse);
    });

    testWidgets('says of a channel that lost its bots only what is true', (tester) async {
      await open(tester, editSite, state: siteWith(lume(), bots: ['Vega']));
      await press(tester, 'Apagar o canal');
      sees('O bot, com a pasta e a conversa dele com você.');
    });
  });

  group('a name that others chose', () {
    /// It turns the text after it around, and hides a letter.
    const trick = 'sa\u202Eite\u200B';
    String apart(String text) => '\u2068$text\u2069';
    Finder exactly(String text) =>
        find.byWidgetPredicate((widget) => widget is Text && (widget.data ?? widget.textSpan!.toPlainText()) == text);

    testWidgets('is shown in the row of the home with nothing in it that a reader may not see', (tester) async {
      await open(tester, editSite, state: siteWith(lume(), name: trick));
      expect(exactly('#sa ite'), findsOneWidget);
      await write(tester, 'a\u202Eb\u2066c');
      expect(exactly('#a b c'), findsOneWidget);
    });

    testWidgets('is clean and apart in each sentence of the page', (tester) async {
      await open(tester, editSite, state: siteWith(lume(), name: trick));
      expect(exactly('Editar ${apart('#sa ite')}'), findsOneWidget);
      await press(tester, 'Apagar o canal');
      expect(exactly('Apagar ${apart('#sa ite')}'), findsOneWidget);
      client.removeSite();
      await settle(tester);
      expect(exactly('${apart('#sa ite')} foi apagado.'), findsOneWidget);
    });

    testWidgets('is clean and apart in what is said of a name that is taken, and of what failed after the owner left', (
      tester,
    ) async {
      await open(tester, newChannel, state: siteWith(lume(), name: 'vitrine\u202E'));
      await write(tester, 'vitrine');
      await pick(tester, 2);
      await press(tester, 'Criar canal');
      expect(exactly('Já existe um canal chamado ${apart('#vitrine')}. Escolha outro nome.'), findsOneWidget);
      await write(tester, trick);
      await press(tester, 'Criar canal');
      await back(tester);
      client.reject(client.idOf<MakeChannel>(), CommandRejectionKnown.invalid);
      await settle(tester);
      expect(exactly('${apart('#sa ite')} não foi criado. O serviço não aceitou o conteúdo.'), findsOneWidget);
    });

    testWidgets("keeps the direction of a bot's name inside it", (tester) async {
      const hebrew = '\u05D0\u05D1';
      final bots = [
        for (final each in team(['Vega', 'Oto'])) each.name == 'Vega' ? named(each, '$hebrew\u202E') : each,
      ];
      await open(tester, editSite, state: lume(bots: bots));
      expect(exactly('${apart(hebrew)} e ${apart('Oto')}'), findsOneWidget);
      await showWidget(
        tester,
        ChannelArrived(client.state.channels.firstWhere((c) => c.channelId == site)),
        client: client,
      );
      expect(exactly('${apart(hebrew)} e ${apart('Oto')} leem o que você escrever aqui.'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      await open(
        tester,
        newChannel,
        state: lume(bots: [bots.first], channels: const []),
      );
      expect(says('só $hebrew está aqui.'), findsOneWidget);
    });
  });

  group('a service that makes channels and no bots', () {
    final channelsOnly = lume(bots: team(['Íris']), channels: const []).copyWith(abilities: {AbilityKnown.channels});

    testWidgets('has the page for a new one', (tester) async {
      await open(tester, newChannel, state: lume().copyWith(abilities: {AbilityKnown.channels}));
      sees('Novo canal');
      expect(field, findsOneWidget);
    });

    testWidgets('does not send the owner to make a bot when a channel needs one more', (tester) async {
      await open(tester, newChannel, state: channelsOnly);
      sees('Por enquanto só Íris está aqui.');
      seesNot('Crie outro bot e volte.');
      seesNot('Novo bot');
      await press(tester, 'Ver o início');
      expect(history.hash, '#/');
    });
  });

  testWidgets('a service that makes no channels has no page for them: each address shows the list', (tester) async {
    for (final state in [
      lume().copyWith(abilities: {}),
      lume().copyWith(abilities: {AbilityKnown.makeBots, AbilityKnown.existingFolders}),
      lume().copyWith(spaces: const []),
    ]) {
      for (final at in [newChannel, editSite]) {
        await open(tester, at, state: state);
        expect(find.byType(ChannelScreen), findsNothing);
        expect(client.state.channelDraft, isNull);
        await tester.pumpWidget(const SizedBox());
      }
    }
  });

  group('the faces of a channel', () {
    Future<void> show(WidgetTester tester, List<String> names, {double scale = 1}) => showWidget(
      tester,
      ChannelFaces([for (final name in names) botNamed(name)], around: const Color(0xff222222)),
      client: FakeClient(lume()),
      textScale: scale,
    );

    for (final (n, size) in [(1, 36.0), (2, 28.0), (3, 22.0), (4, 22.0)]) {
      testWidgets('of $n stand in the box of one, each its own', (tester) async {
        await show(tester, byJob.take(n).toList());
        expect(tester.getSize(find.byType(ChannelFaces)), const Size.square(46));
        final faces = find.byType(Avatar);
        expect(faces, findsNWidgets(n));
        final box = tester.getRect(find.byType(ChannelFaces));
        final places = [for (var i = 0; i < n; i++) tester.getRect(faces.at(i))];
        expect(places.every((place) => place.width == size && box.contains(place.topLeft)), isTrue);
        expect(places.every((place) => box.inflate(0.01).contains(place.bottomRight)), isTrue);
        expect(places.toSet(), hasLength(n));
      });
    }

    testWidgets('past four are three and how many more, at the same size in a large font', (tester) async {
      await show(tester, byJob.take(8).toList(), scale: 2);
      expect(find.byType(Avatar), findsNWidgets(3));
      final more = tester.getRect(says('+5'));
      final box = tester.getRect(find.byType(ChannelFaces));
      expect(box.contains(more.topLeft) && box.contains(more.bottomRight), isTrue);
    });

    testWidgets('of nobody are the mark of a channel, and a bot that is gone has none', (tester) async {
      await show(tester, ['Ninguém']);
      expect(find.byType(Avatar), findsNothing);
      sees('#');
    });
  });

  group('the page', () {
    for (final (name, size) in [('phone', phone), ('halves', halves), ('side', side), ('three', three)]) {
      for (final scale in [1.0, 2.0]) {
        testWidgets('is whole at the width of $name, with the text at ${scale * 100}%', (tester) async {
          await open(tester, newChannel, size: size, scale: scale);
          await write(tester, 'legendas e textos das paredes de todas as salas da exposição de inverno, parte 2');
          await pick(tester, 8);
          expect(says('Criar canal').hitTestable(), findsOneWidget);
          await tester.pumpWidget(const SizedBox());
          await open(tester, editSite, size: size, scale: scale);
          await write(tester, 'sites');
          await press(tester, 'Apagar o canal');
          final page = tester.state<ScrollableState>(
            find.descendant(of: find.byType(PageFrame), matching: find.byType(Scrollable)).first,
          );
          page.position.jumpTo(page.position.maxScrollExtent);
          await tester.pump();
          await press(tester, 'Apagar #site');
          // An overflow would have failed the test by now.
          for (final text in ['Salvar', 'Descartar', 'Confirmar: apagar', 'Cancelar']) {
            expect(says(text).hitTestable(), findsOneWidget, reason: text);
          }
          expect(says('Editar #site').hitTestable(), findsOneWidget);
        });
      }
    }

    testWidgets('has its buttons at the top beside the list, and at the foot where the places are', (tester) async {
      await open(tester, editSite, size: three);
      await write(tester, 'sites');
      final top = tester.getRect(find.byType(PageFrame)).top;
      final [reset, save] = [tester.getRect(says('Descartar')), tester.getRect(says('Salvar'))];
      expect([reset.bottom, save.bottom], everyElement(lessThan(top + 64)));
      expect(reset.right, lessThan(save.left));
      resize(tester, phone);
      await settle(tester);
      expect(tester.getRect(says('Salvar')).top, greaterThan(700));
      expect(written(tester), 'sites');
    });

    testWidgets('is said to a screen reader in the words of the React app', (tester) async {
      await open(tester, editSite);
      expect(find.bySemanticsLabel('Como aparece no início'), findsOneWidget);
      expect(find.bySemanticsLabel('Medições, Vega'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('^Nome')), findsWidgets);
      expect(find.bySemanticsLabel('Voltar'), findsOneWidget);
      expect(tester.getSemantics(field).label, startsWith('Nome'));
      await ask(tester);
      expect(find.bySemanticsLabel(t.devices.again), findsOneWidget);
    });

    testWidgets('a bot is put in and taken out with the keyboard', (tester) async {
      await open(tester, newChannel);
      focusIn(tester, find.ancestor(of: says('Alertas'), matching: find.byType(Press)).first);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();
      expect(isIn(tester, 'Íris'), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();
      expect(isIn(tester, 'Íris'), isFalse);
    });

    testWidgets('an event that it does not show rebuilds nothing of it', (tester) async {
      await open(tester, editSite);
      final page = find.byType(ChannelScreen);
      for (final (what, event) in <(String, VoidCallback)>[
        ('a bot starts to work', () => client.change((state) => doing(state, 'Pipa', BotActivityKnown.working))),
        ('a message comes to the channel', () => client.change((state) => hears(state, site, said('chegou')))),
        (
          'another channel changes',
          () => client.event(ChannelChanged(channel: channel('versao', 'v3', ['Sol', 'Pipa']))),
        ),
      ]) {
        final rebuilt = await rebuiltBy(tester, event);
        expect(outside(rebuilt, page), hasLength(rebuilt.length), reason: what);
      }
    });

    testWidgets('a letter of the name rebuilds what shows it, and no bot of the list', (tester) async {
      await open(tester, newChannel);
      await write(tester, 'a');
      final rebuilt = await rebuiltBy(tester, () => client.changeChannel((draft) => draft.copyWith(name: 'ab')));
      expect(rebuilt, isNotEmpty);
      final rows = {for (final element in find.byType(Avatar).evaluate()) element};
      expect(rebuilt.where(rows.contains), isEmpty);
      expect(rebuilt.any((element) => element.widget is PageFrame), isFalse);
      final chosen = await rebuiltBy(tester, () => client.changeChannel((draft) => toggled(draft, botNamed('Sol'))));
      expect(chosen.where((element) => element.widget is Avatar).length, lessThanOrEqualTo(1));
    });
  });

  testWidgets('what another device does to a channel whose page is closed is not told', (tester) async {
    await open(tester, editSite, size: three);
    await back(tester);
    await hush(tester);
    client.removeSite();
    await settle(tester);
    seesNot('foi apagado');
  });
}
