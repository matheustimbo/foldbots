// The owner's devices as the screens order them, and what the contract's cases say of them.
import 'dart:convert';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/devices.dart';
import 'package:test/test.dart';

import 'support/sequences.dart';

/// [left]: the service says whether its author left.
Device _device(
  String id, {
  String? by,
  bool? left,
  int added = 1,
  int seen = 1,
  String? name,
}) => Device(
  clientId: ClientId(id),
  name: name ?? id,
  addedAt: Timestamp('2026-11-${'$added'.padLeft(2, '0')}T10:00:00Z'),
  lastSeenAt: Timestamp('2026-12-${'$seen'.padLeft(2, '0')}T10:00:00Z'),
  way: DeviceWayKnown.network,
  noticed: true,
  addedBy: by == null ? null : ClientId(by),
  authorRemoved: left,
);

RemovedDevice _removed(
  String name,
  List<String> letIn, {
  bool looked = false,
}) => RemovedDevice(
  clientId: ClientId(name.toLowerCase()),
  name: name,
  letIn: [for (final id in letIn) ClientId(id)],
  looked: looked,
);

const _me = ClientId('me');
List<String> _ids(Iterable<Device> devices) => [
  for (final d in devices) d.clientId.value,
];
List<List<Object>> _drawn(
  List<Device> devices, [
  List<RemovedDevice> removed = const [],
  List<Device>? all,
]) => [
  for (final (:device, :depth, :more) in byAuthor(devices, removed, all))
    [device.clientId.value, depth, more.map((m) => m ? 1 : 0).join()],
];
List<String?> _authors(List<Device> list, List<RemovedDevice> notes) => [
  for (final d in list)
    switch (authorOf(d, list, notes)) {
      null => null,
      RemovedAuthor() => 'removed',
      KnownAuthor(:final device) => device.clientId.value,
    },
];

/// As plain values, which compare by what they hold.
Object? _plain(List<RemovedDevice> notes) => jsonDecode(writeRemoved(notes));
Object? _left(Aftermath? after) => after == null
    ? null
    : {
        'gone': after.gone,
        'left': [
          for (final (:device, :by) in after.left) [device.clientId.value, by],
        ],
      };

void main() {
  final cases = contractCases();
  List<Json> of(String kind) => (cases[kind]! as List<Object?>).cast<Json>();

  group('the kind of a device', () {
    for (final (name, kind) in [
      ('Celular antigo', DeviceKind.phone),
      ('Safari no iPhone', DeviceKind.phone),
      ('Chrome no Android', DeviceKind.phone),
      ('Tablet da cozinha', DeviceKind.tablet),
      ('Safari no iPad', DeviceKind.tablet),
      ('Notebook do escritório', DeviceKind.notebook),
      ('Chrome no Chromebook', DeviceKind.notebook),
      ('Computador do escritório', DeviceKind.computer),
      ('Monitor da recepção', DeviceKind.computer),
      ('Firefox no Linux', DeviceKind.computer),
      ('Edge no Windows', DeviceKind.computer),
      ('TV da sala', DeviceKind.tv),
      ('TELEVISÃO', DeviceKind.tv),
      // The first word that says it wins.
      ('Celular da TV', DeviceKind.phone),
      ('TV do tablet', DeviceKind.tv),
      // Part of another word says nothing.
      ('Ativo', null),
      ('Aparelho da Ana', null),
      ('', null),
    ]) {
      test('called "$name" is ${kind?.name}', () {
        expect(deviceKind(name), kind);
      });
    }
  });

  group('the devices used lately', () {
    test('come with this one first, and then the one seen last', () {
      final devices = [
        _device('a', seen: 3),
        _device('b', seen: 9),
        _device('me', seen: 1),
        _device('c', seen: 5),
      ];
      expect(_ids(byLastUse(devices, _me)), ['me', 'b', 'c', 'a']);
    });

    test('seen in the same hour keep the order of the list', () {
      final devices = [_device('a'), _device('b'), _device('c')];
      expect(_ids(byLastUse(devices, null)), ['a', 'b', 'c']);
    });
  });

  group('the devices by who let them in', () {
    test('come under the one that let them in, the one added first first', () {
      final devices = [
        _device('c', by: 'a', added: 4),
        _device('a', added: 1),
        _device('d', by: 'b', added: 5),
        _device('b', by: 'a', added: 2),
        _device('e', added: 3),
      ];
      // `more`: at each level, whether another one comes below on the same line.
      expect(_drawn(devices), [
        ['a', 0, ''],
        ['b', 1, '1'],
        ['d', 2, '10'],
        ['c', 1, '0'],
        ['e', 0, ''],
      ]);
    });

    test('start a branch when their author is not in the list', () {
      expect(_drawn([_device('b', by: 'gone'), _device('c', by: 'b')]), [
        ['b', 0, ''],
        ['c', 1, '0'],
      ]);
    });

    test('start a branch when their author was removed, with those they let '
        'in', () {
      final devices = [
        _device('office'),
        _device('phone', by: 'office', added: 2),
        _device('tv', by: 'phone', added: 3),
        _device('direct', by: 'office', added: 4),
      ];
      final notes = [
        _removed('Laptop', ['phone'], looked: true),
      ];
      expect(_drawn(devices, notes), [
        ['office', 0, ''],
        ['direct', 1, '0'],
        ['phone', 0, ''],
        ['tv', 1, '0'],
      ]);
      // While the one that is noted is still in, nobody moved. It counts also when it is not among
      // those that are drawn.
      final all = [...devices, _device('laptop', by: 'office')];
      expect(_drawn(devices, notes, all).map((row) => row.take(2)), [
        ['office', 0],
        ['phone', 1],
        ['tv', 2],
        ['direct', 1],
      ]);
    });

    for (final author in of('authors')) {
      test(author['about'], () {
        final devices = author['devices']! as List<Object?>;
        final unknown = author['unknownAuthor']! as List<Object?>;
        final list = devices.map(Device.fromJson).toList();
        final rows = byAuthor(list, const []);
        expect(_ids(rows.map((r) => r.device)), unorderedEquals(_ids(list)));
        expect(
          _ids([
            for (final d in list)
              if (d.addedBy != null &&
                  !list.any((o) => o.clientId == d.addedBy))
                d,
          ]),
          unknown,
        );
        for (final (:device, :depth, more: _) in rows) {
          if (unknown.contains(device.clientId.value)) expect(depth, 0);
        }
      });
    }
  });

  group('what a removal leaves behind', () {
    final chain = [
      _device('office', name: 'Office'),
      _device('laptop', by: 'office', name: 'Laptop'),
      _device('phone', by: 'laptop'),
      _device('me', by: 'office'),
      _device('other', by: 'office'),
    ];

    test('is noted before the device leaves: who had come in by it, this one '
        'too', () {
      expect(_ids(letInBy(chain, const ClientId('office'), const [])), [
        'laptop',
        'me',
        'other',
      ]);
      expect(letInBy(chain, const ClientId('phone'), const []), isEmpty);
    });

    test('has a device once, whatever the chain: who moved up was let in by '
        'the one that left first', () {
      const office = ClientId('office');
      final moved = [
        _device('office', name: 'Office'),
        _device('phone', by: 'office'),
        _device('me', by: 'office'),
      ];
      final first = [
        _removed('Laptop', ['phone']),
      ];
      expect(_ids(letInBy(moved, office, first)), ['me']);
      final notes = [
        ...first,
        _removed('Office', _ids(letInBy(moved, office, first))),
      ];
      expect(_left(aftermath([_device('phone'), _device('me')], notes, _me)), {
        'gone': ['Laptop', 'Office'],
        'left': [
          ['phone', 'Laptop'],
        ],
      });
      // While it is in, it is their author.
      expect(_authors(chain, first).sublist(2, 4), ['laptop', 'office']);
    });

    test('says who let a device in only while that is true', () {
      final list = [
        _device('office'),
        _device('phone', by: 'office'),
        _device('direct', by: 'office'),
        _device('alone'),
        _device('lost', by: 'nobody'),
      ];
      expect(_authors(list, []), [null, 'office', 'office', null, null]);
      expect(
        _authors(list, [
          _removed('Laptop', ['phone', 'alone'], looked: true),
        ]),
        [null, 'removed', 'office', 'removed', null],
      );
    });

    test('is told by the service when it says so, whatever this device '
        'noted', () {
      final list = [
        _device('office', left: false),
        _device('phone', by: 'office', left: true),
        _device('direct', by: 'office', left: false),
        _device('top', left: true),
        _device('older', by: 'office'),
      ];
      expect(_authors(list, []), [
        null,
        'removed',
        'office',
        'removed',
        'office',
      ]);
      // Let in again since by another, or never let in by that one: the note is of before. Of the
      // last the service does not say.
      expect(
        _authors(list, [
          _removed('Laptop', ['office', 'phone', 'direct', 'older']),
        ]),
        [null, 'removed', 'office', 'removed', 'removed'],
      );
      expect(_ids(letInBy(list, const ClientId('office'), const [])), [
        'direct',
        'older',
      ]);
      expect(_drawn(list).map((row) => row.take(2)), [
        ['office', 0],
        ['direct', 1],
        ['older', 1],
        ['phone', 0],
        ['top', 0],
      ]);
    });

    test('leaves no note once the owner looked, when the service says it of '
        'each', () {
      final looked = _removed('Laptop', ['phone', 'tv'], looked: true);
      final phone = _device('phone', left: true);
      final all = [phone, _device('tv', left: true), _device('me')];
      expect(keptNotes(all, [looked], _me), isEmpty);
      final unseen = _removed('Laptop', ['phone', 'tv']);
      expect(
        keptNotes(all, [unseen], _me),
        hasLength(1),
        reason: 'they are still to look at',
      );
      expect(
        _plain(keptNotes([phone, _device('tv'), _device('me')], [looked], _me)),
        _plain([looked]),
        reason: 'of one of them only the note tells',
      );
    });

    test('keeps its note while one of them is in, and shows it until the '
        'owner looked', () {
      final list = [_device('phone'), _device('me')];
      final looked = _removed('Laptop', ['phone', 'tv'], looked: true);
      expect(
        _plain(keptNotes(list, [looked], _me)),
        _plain([
          _removed('Laptop', ['phone'], looked: true),
        ]),
      );
      expect(aftermath(list, [looked], _me), isNull);
      expect(keptNotes([_device('me')], [looked], _me), isEmpty);
      // With this device alone left of it there is nothing to look at, and the note stays.
      expect(
        _plain(
          keptNotes(
            [_device('me')],
            [
              _removed('Laptop', ['me']),
            ],
            _me,
          ),
        ),
        _plain([
          _removed('Laptop', ['me'], looked: true),
        ]),
      );
    });

    test('is shown once it left, and not while it is still in', () {
      final notes = [
        _removed('Office', ['laptop', 'other']),
      ];
      expect(aftermath(chain, notes, null), isNull);
      expect(_left(aftermath(chain.sublist(1), notes, null)), {
        'gone': ['Office'],
        'left': [
          ['laptop', 'Office'],
          ['other', 'Office'],
        ],
      });
    });

    test('goes on with those the next one had let in, and leaves out who left '
        'by any way', () {
      final notes = [
        _removed('Office', ['laptop', 'other']),
        _removed('Laptop', ['phone']),
      ];
      expect(_left(aftermath([_device('phone'), _device('me')], notes, null)), {
        'gone': ['Office', 'Laptop'],
        'left': [
          ['phone', 'Laptop'],
        ],
      });
    });

    test('is nothing once nobody is left to look at', () {
      final notes = [
        _removed('Office', ['laptop']),
      ];
      expect(aftermath([_device('me')], notes, null), isNull);
    });
  });

  group('the answer to a link that was asked for', () {
    for (final link in of('linkAnswers')) {
      test(link['about'], () {
        final reply = Reply.fromJson(link['reply']);
        expect(
          afterLinkAsked(reply, waiting: link['waiting']! as bool).name,
          link['then'],
        );
      });
    }
  });

  group('where a link is opened', () {
    final code = 'L' * 22;
    for (final (about, address, origin, at, hereOnly) in [
      (
        'at the address the service names',
        'https://casa.example',
        'http://localhost:4180',
        'https://casa.example',
        false,
      ),
      (
        'at the origin this client uses, when the service names none',
        null,
        'https://bots.example:8443',
        'https://bots.example:8443',
        false,
      ),
      (
        'nowhere else, by a name of the computer alone',
        null,
        'http://127.0.0.1:4180',
        'http://127.0.0.1:4180',
        true,
      ),
      (
        'nor by its other one',
        null,
        'http://localhost:4180',
        'http://localhost:4180',
        true,
      ),
      (
        'nor by its newer address',
        null,
        'http://[::1]:4180',
        'http://[::1]:4180',
        true,
      ),
    ]) {
      test('is $about', () {
        expect(linkAt(address, origin, DeviceLinkCode(code)), (
          url: '$at/pair#$code',
          hereOnly: hereOnly,
        ));
      });
    }
  });

  group('the notes of the removed devices, as this device kept them', () {
    const note = {
      'clientId': 'a',
      'name': 'Celular',
      'letIn': ['b'],
      'looked': true,
    };
    test('are read back, and what is not one is left out', () {
      final kept = jsonEncode([
        note,
        null,
        3,
        {...note, 'letIn': 'b'},
        {...note, 'name': 1},
        {...note}..remove('looked'),
      ]);
      expect(_plain(readRemoved(kept)), [note]);
    });
    test('are none when there is nothing, or something else', () {
      for (final kept in [null, '{}', '3', 'nope']) {
        expect(readRemoved(kept), isEmpty);
      }
    });
  });
}
