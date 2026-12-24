// The rules of the page that makes a bot, and of the folder it works in.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/bots.dart';
import 'package:foldbots_client/testing.dart';
import 'package:test/test.dart';

const _spaces = [Space(spaceId: SpaceId('sp'), name: 'Lume')];

ClientState _state({
  Set<AbilityKnown> abilities = const {
    AbilityKnown.makeBots,
    AbilityKnown.existingFolders,
  },
  int version = 5,
  bool? hadBots,
  List<Bot> bots = const [],
  List<Channel> channels = const [],
}) => const ClientState().copyWith(
  serviceVersion: (version,),
  spaces: _spaces,
  abilities: abilities,
  hadBots: (hadBots,),
  bots: bots,
  channels: channels,
);

double _half() => 0.5;
final _guided = newDraft(MakePage.guided, _half);
final _filled = newDraft(
  MakePage.quick,
  _half,
).copyWith(name: ' Nuno ', job: 'Textos');

const _projects = FolderPath('Projetos');
const _posters = FolderPath('Projetos/cartazes');

FolderEntry _entry(
  String name, {
  FolderState state = FolderStateKnown.free,
  bool git = false,
}) => FolderEntry(name: FolderName(name), state: state, git: git);

FolderList _failing(CommandRejection refusal, [FolderProblem? problem]) =>
    FolderList(failed: Failed(Rejected(refusal), folderProblem: problem));

final _tree = {
  homeFolder: FolderList(
    more: false,
    folders: [
      _entry('FoldBots', state: FolderStateKnown.openOnly),
      _entry('Projetos', state: FolderStateKnown.openOnly),
    ],
  ),
  _projects: FolderList(
    more: false,
    folders: [
      _entry('cartazes', git: true),
      _entry('contas', state: FolderStateKnown.takenByBot),
      _entry('site', state: FolderStateKnown.holdsBot),
      _entry('later', state: const FolderStateUnknown('x')),
    ],
  ),
  _posters: const FolderList(more: false),
};

Place _at(
  String text, {
  Map<FolderPath, FolderList>? lists,
  Set<FolderPath> named = const {},
}) => placeOf(lists ?? _tree, readWritten(text), named);

final _noTrouble = isA<Place>().having((p) => p.trouble, 'trouble', isNull);
Matcher _opens(String open, Object? trouble) => isA<Place>()
    .having((p) => p.open.value, 'open', open)
    .having((p) => p.trouble, 'trouble', trouble);
Matcher _missing(String name, String? make) => isA<FolderMissing>()
    .having((t) => t.name, 'name', name)
    .having((t) => t.make?.value, 'make', make);

void main() {
  group('which page opens', () {
    for (final (hadBots, page) in [
      (false, MakePage.guided),
      (true, MakePage.quick),
      // A service that does not tell is not one that says there never was a bot.
      (null, MakePage.quick),
    ]) {
      test('hadBots $hadBots: ${page.name}', () {
        expect(pageFor(_state(hadBots: hadBots)), page);
      });
    }

    test('none on a service of version 4, whatever it lists, nor on one that '
        'does not make bots', () {
      expect(canMakeBots(_state(version: 4)), isFalse);
      expect(canMakeBots(_state(abilities: {})), isFalse);
      expect(canMakeBots(_state()), isTrue);
    });

    test('counts the bots before the conversations', () {
      final bots = [for (var i = 0; i < 50; i++) aBot('b$i')];
      final channels = [
        for (var i = 0; i < 100; i++) aChannel('c$i', bots: const []),
      ];
      expect(fullOf(_state(bots: bots, channels: channels)), FullOf.bots);
      final fewer = bots.sublist(1);
      expect(
        fullOf(_state(bots: fewer, channels: channels)),
        FullOf.conversations,
      );
      expect(
        fullOf(_state(bots: fewer, channels: channels.sublist(1))),
        isNull,
      );
    });
  });

  group('the guided page', () {
    test('goes through the questions, and back to the first one that '
        'misses', () {
      expect(sameLook(_guided.look, firstLook), isTrue);
      expect(stepsLeft(_guided), [
        MakeStep.name,
        MakeStep.job,
        MakeStep.folder,
      ]);
      final third = goOn(goOn(_guided));
      expect(third.at, MakeStep.job);
      final again = third.copyWith(at: MakeStep.look);
      expect(stepsLeft(again), [MakeStep.job, MakeStep.folder]);
      expect(goOn(again).at, MakeStep.job);
      expect(goOn(goOn(third)).at, MakeStep.rest);
    });

    test('calls a bot by its name only when that fits a sentence', () {
      expect(spokenInDraft(_filled), 'Nuno');
      expect(spokenInDraft(_filled.copyWith(name: 'a' * 18)), 'a' * 18);
      expect(spokenInDraft(_filled.copyWith(name: 'a' * 19)), isNull);
      expect(spokenInDraft(_guided), isNull);
    });
  });

  group('what misses', () {
    test('names each empty field, and a name that is taken whatever its case, '
        'accents and spaces', () {
      Object? taken(List<Wrong> wrong) => switch (wrong) {
        [WrongTaken(:final holder)] => holder,
        _ => wrong,
      };
      expect(emptyFields(_guided), [BotField.name, BotField.job]);
      final nothing = wrongWith(_state(), _guided.copyWith(folder: (null,)));
      expect(nothing, everyElement(isA<WrongMissing>()));
      expect(nothing.map((w) => w.field), BotField.values);
      expect(
        taken(
          wrongWith(
            _state(bots: [aBot('n', name: 'Núno')]),
            _filled.copyWith(name: 'nuno'),
          ),
        ),
        (by: HolderKind.bot, name: 'Núno'),
      );
      expect(taken(wrongWith(_state(), _filled.copyWith(name: 'lume'))), (
        by: HolderKind.space,
        name: 'Lume',
      ));
    });
  });

  group('the command', () {
    test('has the draft as the contract takes it', () {
      expect(makeCommand(_state(), _filled, 'Escreve.')?.toJson(), {
        'type': 'makeBot',
        'spaceId': 'sp',
        'name': 'Nuno',
        'job': 'Textos',
        'look': _filled.look.toJson(),
        'folder': {'kind': 'fresh', 'name': 'textos'},
        'acts': 'directly',
        'publishes': 'asksToSend',
        'strength': 'strongest',
        'role': 'Escreve.',
      });
      expect(makeCommand(_state(), _guided, null), isNull);
      expect(makeCommand(_state(abilities: {}), _filled, null), isNull);
    });

    test('never carries what the service does not list', () {
      final all = _filled.copyWith(
        work: (
          strength: StrengthKnown.strongest,
          acts: ActsKnown.asksFirst,
          publishes: PublishesKnown.onItsOwn,
        ),
        folder: (const PlacePick(_posters, isNew: false, git: true),),
      );
      final less = makeCommand(
        _state(abilities: {AbilityKnown.makeBots}),
        all,
        null,
      );
      expect(less?.acts, ActsKnown.directly);
      expect(less?.publishes, PublishesKnown.asksToSend);
      expect(less?.folder, isA<FreshFolder>());
      final everything = _state(
        abilities: {
          AbilityKnown.makeBots,
          AbilityKnown.existingFolders,
          AbilityKnown.asksFirst,
          AbilityKnown.publishOnItsOwn,
        },
      );
      expect(takenBy(everything, all), same(all));
      expect(makeCommand(everything, all, null)?.folder.toJson(), {
        'kind': 'use',
        'path': 'Projetos/cartazes',
      });
    });

    test('draws another face for the same character', () {
      final drawn = drawnLook(
        const Look(
          shape: ShapeKnown.sheet,
          color: BotColorKnown.mint,
          eyes: EyesKnown.oval,
          mouth: MouthKnown.smile,
          cheek: CheekKnown.plain,
          temperament: TemperamentKnown.shy,
        ),
        () => 0.99,
      );
      expect(drawn.toJson(), {
        'shape': 'loaf',
        'color': 'ice',
        'eyes': 'wide',
        'mouth': 'frown',
        'cheek': 'spot',
        'temperament': 'shy',
      });
      expect(drawnLook(firstLook, () => 0.54).cheek, CheekKnown.plain);
    });
  });

  // The same cases as the service's own, in `crates/central/src/names.rs`: a name that one takes,
  // the other takes.
  group('two names', () {
    for (final (one, other) in [
      ('Pipa', 'PIPA'),
      ('José', 'jose'),
      ('José', 'Jose\u0301'),
      ('  Bia   Luz ', 'bia luz'),
      ('Bia\u00a0Luz', 'Bia Luz'),
      ('ÇÃO', 'cao'),
      ('İnci', 'inci'),
    ]) {
      test('"$one" and "$other" are the same: capitals, accents and extra '
          'spaces make no other', () {
        expect(sameName(one, other), isTrue);
      });
    }

    for (final (one, other) in [
      ('Pipa', 'Pipo'),
      ('Bia Luz', 'BiaLuz'),
      ('कु', 'कू'),
    ]) {
      test('"$one" and "$other" are two: the marks of other scripts are vowels '
          'and tones', () {
        expect(sameName(one, other), isFalse);
      });
    }
  });

  group('the folder made for a bot', () {
    for (final (job, name) in [
      ('Textos', 'textos'),
      ('  Edição de Vídeo ', 'edicao-de-video'),
      ('C++ / café!', 'c-cafe'),
      ('日本', 'bot'),
    ]) {
      test('"$job": $name', () => expect(freshFolderName(job), name));
    }

    test('is expected to get a number beside one of its name', () {
      expect(expectedFolderName('Textos', ['contas']), 'textos');
      expect(expectedFolderName('Textos', ['Textos', 'textos-2']), 'textos-3');
    });
  });

  group('what stays on the device', () {
    test('comes back as it was, with the text of a bot that was asked for', () {
      final draft = goOn(_guided).copyWith(
        name: 'Nuno',
        folder: (
          const PlacePick(FolderPath('Projetos/a'), isNew: false, git: true),
        ),
      );
      const asked = (text: '{}', clientId: ClientId('client-1'));
      final kept = encodeKept((draft: draft, asked: asked));
      final back = decodeKept(kept);
      expect(back.asked, asked);
      expect(back.draft?.name, 'Nuno');
      expect(back.draft?.page, MakePage.guided);
      expect(back.draft?.at, MakeStep.name);
      expect(back.draft?.answered, {MakeStep.look});
      expect(back.draft?.work, draft.work);
      expect(
        back.draft?.folder,
        isA<PlacePick>()
            .having((p) => p.path.value, 'path', 'Projetos/a')
            .having((p) => p.isNew, 'isNew', isFalse)
            .having((p) => p.git, 'git', isTrue),
      );
      expect(encodeKept(back), kept);
      expect(encodeKept((draft: null, asked: null)), isNull);
    });
    test('has the shape that the two apps share', () {
      const asked = (text: 'T', clientId: ClientId('client-1'));
      expect(
        encodeKept((draft: null, asked: asked)),
        '{"version":1,"draft":null,"asked":{"text":"T","clientId":"client-1"}}',
      );
      final channel = encodeKeptChannel(asked)!;
      expect(
        channel,
        '{"version":1,"asked":{"text":"T","clientId":"client-1"}}',
      );
      expect(decodeKeptChannel(channel), asked);
      expect(encodeKeptChannel(null), isNull);
      // An app of before reads the text as a command, finds none, and sends nothing.
      expect(
        () => CommandEnvelope.fromText(channel),
        throwsA(isA<ContractDecodeError>()),
      );
    });
    test('is read as an app of before kept it', () {
      const unknown = (text: 'T', clientId: null);
      expect(decodeKept('{"version":1,"asked":{"text":"T"}}').asked, unknown);
      expect(decodeKeptChannel('T'), unknown);
    });
    for (final text in [
      null,
      '',
      'nope',
      '{}',
      '{"version":2,"draft":{}}',
      '{"version":1,"draft":{"name":3}}',
    ]) {
      test('reads nothing in $text', () {
        expect(decodeKept(text), (draft: null, asked: null));
      });
    }
  });

  group('a path the owner wrote', () {
    test('takes ~/ and / at its ends, and shows no hidden folder', () {
      Matcher path(String path) =>
          isA<WrittenPath>().having((w) => w.path.value, 'path', path);
      expect(readWritten(' ~/Projetos/cartazes/ '), path('Projetos/cartazes'));
      expect(readWritten('~'), path(''));
      expect(
        readWritten('Projetos/.git/x'),
        isA<WrittenWrong>()
            .having((w) => w.hidden, 'hidden', isTrue)
            .having((w) => w.upTo.value, 'upTo', 'Projetos'),
      );
      expect(
        readWritten('a/${'b' * 1024}'),
        isA<WrittenWrong>().having((w) => w.hidden, 'hidden', isFalse),
      );
    });

    test('opens a folder whose state the one above it tells', () {
      final posters = _at('Projetos/cartazes');
      expect(posters, _opens('Projetos/cartazes', isNull));
      expect(
        posters.state,
        isA<PlaceKnown>().having(
          (s) => s.state,
          'state',
          FolderStateKnown.free,
        ),
      );
      expect(posters.git, isTrue);
      expect(posters.reads, [_projects, _posters]);
      final home = _at('');
      expect(home, _opens('', isNull));
      expect(home.state, PlaceHere.home);
      expect(home.reads, [homeFolder]);
    });

    test('says why it does not open, over the nearest one that does', () {
      expect(_at('Projetos/contas'), _opens('Projetos', isA<FolderOfBot>()));
      expect(
        _at('Projetos/novo'),
        _opens('Projetos', _missing('novo', 'Projetos/novo')),
      );
      expect(_at('Projetos/later'), _opens('Projetos', isA<FolderRefused>()));
      expect(_at('Projetos/${'b' * 1024}').trouble, FolderClosed.notAllowed);
      expect(_at('Projetos/.git'), _opens('Projetos', FolderClosed.notAllowed));
      // The home takes no new folder.
      expect(_at('novo'), _opens('', _missing('novo', null)));
      final deep = {
        ..._tree,
        const FolderPath('Projetos/nada'): _failing(
          CommandRejectionKnown.folderRefused,
          FolderProblemKnown.missing,
        ),
      };
      expect(
        _at('Projetos/nada/fundo', lists: deep),
        _opens('Projetos', _missing('fundo', null)),
      );
    });

    test('keeps what the service said of one it does not open, also for a '
        'folder inside it', () {
      Place refused(String path, FolderProblem problem) => _at(
        path,
        lists: {
          ..._tree,
          _posters: _failing(CommandRejectionKnown.folderRefused, problem),
        },
      );
      for (final path in ['Projetos/cartazes', 'Projetos/cartazes/fundo']) {
        expect(
          refused(path, FolderProblemKnown.cannotWork),
          _opens('Projetos', FolderClosed.cannotWork),
        );
        expect(
          refused(path, const FolderProblemUnknown('later')),
          _opens(
            'Projetos',
            isA<FolderRefused>().having(
              (t) => t.reason,
              'reason',
              const Rejected(CommandRejectionKnown.folderRefused),
            ),
          ),
        );
        expect(
          refused(path, FolderProblemKnown.notAllowed),
          _opens('Projetos', FolderClosed.notAllowed),
        );
      }
    });

    test('waits for a list, and for the rest of it before it says that a '
        'folder is not there', () {
      final other = _at('Outra/coisa');
      expect(other, _noTrouble);
      expect(other.state, isNull);
      expect(other.list, isNull);
      expect(other.reads, [const FolderPath('Outra')]);
      final part = _at(
        'Projetos/zz',
        lists: {
          _projects: FolderList(folders: [_entry('a')]),
        },
      );
      expect(part, _noTrouble);
      expect(part.state, isNull);
    });

    test('tells a computer that does not answer from a folder that is not '
        'there', () {
      final away = _failing(CommandRejectionKnown.computerUnreachable);
      expect(_at('Projetos/a', lists: {_projects: away}).noContact, isTrue);
      expect(_at('', lists: {homeFolder: away}).noContact, isTrue);
    });

    test('shows one that the owner named here, and reads nothing for it', () {
      const fresh = FolderPath('Projetos/novo');
      final place = _at('Projetos/novo', named: {fresh});
      expect(place, _opens('Projetos/novo', isNull));
      expect(place.state, PlaceHere.isNew);
      expect(place.reads, isEmpty);
      expect(nameFolder(_projects, ' novo ', ['cartazes']), (
        path: fresh,
        wrong: null,
      ));
      for (final (name, wrong) in [
        ('Cartazes', NameWrong.exists),
        ('.x', NameWrong.hidden),
        ('a/b', NameWrong.impossible),
        (' ', NameWrong.empty),
      ]) {
        expect(nameFolder(_projects, name, ['cartazes']), (
          path: null,
          wrong: wrong,
        ));
      }
    });
  });
}
