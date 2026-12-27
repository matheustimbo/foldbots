import 'package:app/routes/allowed.dart';
import 'package:app/routes/route.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../kit.dart';

/// `allowed` of `App.tsx` and `allowedEdit` of `editing.ts`.
void main() {
  const home = FixedRoute.home;
  final bento = botNamed('Bento');
  final full =
      space(
        [bot('Bento')],
        channels: [
          channel('casa', 'casa', ['Bento']),
        ],
      ).copyWith(
        spaces: [const Space(spaceId: SpaceId('s'), name: 'Oficina')],
        devices: (const [],),
        update: HeldUpdate(now: anUpdate()),
      );
  ClientState without(AbilityKnown ability) => full.copyWith(abilities: AbilityKnown.values.toSet()..remove(ability));

  const routines = [
    RoutinesRoute(),
    RoutineRoute(RoutineId('r1')),
    EditRoutineRoute(RoutineId('r1')),
    NewRoutineRoute(),
  ];

  test('goes where it is asked to when the service has it', () {
    for (final route in [
      ...FixedRoute.values.where((route) => route != FixedRoute.notMine),
      TalkRoute(talkWith('Bento')),
      const EditChannelRoute(ChannelId('casa')),
      for (final part in EditPart.values) EditBotRoute(part, bento),
      const TasksRoute(),
      const TaskRoute(TaskId('t1')),
      ...routines,
    ]) {
      expect(allowed(full, route), route, reason: route.hash);
    }
  });

  test('has no devices with a service that does not list them', () {
    final older = full.copyWith(devices: (null,));
    expect(allowed(older, FixedRoute.devices), FixedRoute.settings);
    expect(allowed(older, FixedRoute.addDevice), FixedRoute.settings);
  });

  test('has no tasks with a service that does not offer them', () {
    for (final older in [without(AbilityKnown.tasks), full.copyWith(serviceVersion: (6,))]) {
      expect(allowed(older, const TasksRoute()), home);
      expect(allowed(older, const TaskRoute(TaskId('t1'))), home);
    }
  });

  test('has no routines with a service that does not offer them', () {
    for (final older in [without(AbilityKnown.routines), full.copyWith(serviceVersion: (7,))]) {
      for (final route in routines) {
        expect(allowed(older, route), home, reason: route.hash);
      }
    }
  });

  test('has no page of updates with a service that does not update from the app', () {
    for (final older in [
      without(AbilityKnown.updates),
      full.copyWith(serviceVersion: (updatesSince - 1,)),
      full.copyWith(update: const HeldUpdate()),
    ]) {
      expect(allowed(older, FixedRoute.update), FixedRoute.settings);
    }
  });

  test('makes no bot when the service makes none, and leaves alone one that it is making', () {
    for (final route in [FixedRoute.newBot, FixedRoute.botFace, FixedRoute.botFolder]) {
      expect(allowed(without(AbilityKnown.makeBots), route), home, reason: route.hash);
    }
    final sending = full.copyWith(
      making: (
        Making(
          commandId: const CommandId('c1'),
          command: MakeBot(
            spaceId: const SpaceId('s'),
            name: 'Pipa',
            job: 'Site',
            look: lookOf(BotColorKnown.sun),
            folder: const FreshFolder(name: NewFolderName('site')),
            acts: ActsKnown.directly,
            publishes: PublishesKnown.asksToSend,
            strength: StrengthKnown.strongest,
          ),
          status: const Sending(),
        ),
      ),
    );
    expect(allowed(sending, FixedRoute.botFace), FixedRoute.newBot);
    expect(allowed(without(AbilityKnown.existingFolders), FixedRoute.botFolder), FixedRoute.newBot);
    expect(allowed(without(AbilityKnown.existingFolders), FixedRoute.botFace), FixedRoute.botFace);
  });

  test('has no page of a channel that is not there, or that cannot change', () {
    expect(allowed(without(AbilityKnown.channels), FixedRoute.newChannel), home);
    expect(allowed(without(AbilityKnown.channels), const EditChannelRoute(ChannelId('casa'))), home);
    expect(allowed(full, const EditChannelRoute(ChannelId('gone'))), home);
    expect(allowed(full, EditChannelRoute(talkWith('Bento'))), home, reason: "a bot's own conversation has no page");
    expect(allowed(full, const TalkRoute(ChannelId('gone'))), home);
  });

  test('edits only a bot that is there, and only what can change of it', () {
    final face = EditBotRoute(EditPart.face, bento);
    final folder = EditBotRoute(EditPart.folder, bento);
    final all = EditBotRoute(EditPart.all, bento);
    expect(allowed(full, EditBotRoute(EditPart.all, botNamed('Nobody'))), home);
    final back = talkWith('Bento');
    expect(allowed(full, EditBotRoute(EditPart.all, botNamed('Nobody'), back: back)), TalkRoute(back));
    expect(allowed(without(AbilityKnown.editBots), face), all);
    expect(allowed(without(AbilityKnown.editBots), folder), folder);
    expect(allowed(without(AbilityKnown.changeFolder), folder), all);
    final saving = Saving(
      commandId: const CommandId('c1'),
      command: EditBot(botId: bento),
      status: const Sending(),
    );
    expect(allowed(full.copyWith(savings: {bento: saving}), face), all);
  });

  test('has the page of the folders while there is a notice of one', () {
    expect(allowed(full, FixedRoute.notMine), home);
    expect(allowed(full.copyWith(bots: [inFolder('Bento')]), FixedRoute.notMine), FixedRoute.notMine);
    final sent = {const CommandId('c1'): const NoticeBots(notices: [])};
    expect(allowed(full.copyWith(pending: sent), FixedRoute.notMine), FixedRoute.notMine, reason: 'being dismissed');
  });
}
