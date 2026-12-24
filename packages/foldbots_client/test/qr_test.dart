// Draws a link as a QR code. The expected squares were made by another program: libqrencode 4,
// `qrencode -8 -l M -m 0`.
import 'package:foldbots_client/foldbots_client.dart';
import 'package:test/test.dart';

/// The mask that program chose, and each row as a hexadecimal number, after a leading 1 that keeps
/// its zeros.
const _known = <(String text, int mask, List<String> rows)>[
  (
    'https://lume.example/entrar#q7TnV2xLw9RbKe4HsYd3Zg',
    3,
    [
      '3fd5cfa7f',
      '305994a41',
      '374a1935d',
      '375b73e5d',
      '37424955d',
      '304747041',
      '3fd55557f',
      '20150d600',
      '36e4cea4b',
      '3b145676f',
      '394a58379',
      '2687f71eb',
      '274d2458a',
      '311094b2a',
      '3e78bc474',
      '3e9a178fc',
      '316567ed4',
      '2ebf7d7d8',
      '27cf28c36',
      '2e00e0310',
      '2c4244f2d',
      '3e38a4f21',
      '23f69c3bb',
      '2d90911bb',
      '37e5f85f4',
      '20147e318',
      '3fdd82f50',
      '305a20f1c',
      '374f897f7',
      '375405a2d',
      '375e8cfe4',
      '30453b731',
      '3fdfbda5c',
    ],
  ),
  (
    'https://computador-de-casa.rede-de-exemplo.ts.net:8443/pair#q7TnV2xLw9RbKe4HsYd3Zg-_Ab',
    7,
    [
      '3fc260c487f',
      '30472923541',
      '374b0ad575d',
      '374d1be8e5d',
      '374771bb45d',
      '3056e3daa41',
      '3fd5555557f',
      '2003ee83d00',
      '32dad2bc2a0',
      '3930550194f',
      '32c366d923e',
      '2338d1af417',
      '2a65cd89ac8',
      '3313a56aca2',
      '23f5bee7955',
      '240cbde9a41',
      '32d908d3a28',
      '380548b1161',
      '247a095949b',
      '3b87d089c6a',
      '3fc78b64cfe',
      '282438d94c3',
      '224edf5da22',
      '3e83569b6ff',
      '3b62f98a943',
      '25b81b58289',
      '30e929add53',
      '3d85db9e9e1',
      '2ecf8cf5900',
      '2107379eaa5',
      '3445a038b1d',
      '21225897b8b',
      '3143a4c8bf7',
      '201dcf7c51b',
      '3fccc7cc95c',
      '305b1609914',
      '374d04251f1',
      '375d87d43dd',
      '3743f13481b',
      '304e93dbf22',
      '3fdad3b1936',
    ],
  ),
  (
    'https://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.rede-de-exemplo-bem-comprida.ts.net/pair#q7TnV2xLw9RbKe4HsYd3Zg',
    2,
    [
      '3fc299306b17f',
      '304af6dac1f41',
      '375b80317a35d',
      '3754b21ae3a5d',
      '3753e8fcf185d',
      '305eb6463f441',
      '3fd555555557f',
      '201c384758200',
      '37c0cd7ee3a7c',
      '30997ab863ae4',
      '3dfbe1d40d513',
      '2aa6a02f58013',
      '3f4d54586752d',
      '319cff48eb862',
      '347f4df60d633',
      '2fac1f4a85e59',
      '227a9abd3e7e4',
      '3d90febb94ce0',
      '2c7fae297a00b',
      '2332490d5a272',
      '2c4481f4c3b84',
      '2f973afdc08f8',
      '31f3acfe2e5f1',
      '2b116cc798312',
      '395de1d423b5e',
      '3514d246e3b18',
      '29f4d67c8d7ff',
      '2417401354503',
      '38690e90efaed',
      '3222fca8e3860',
      '39f61eca0d57b',
      '381f6ca46b181',
      '3bea7bbac1b9a',
      '320758f06b381',
      '3ce1778ac186b',
      '34b5bae778130',
      '346f678ae1b55',
      '273b8ed3e3ae8',
      '28c0ee7a2d6e3',
      '2e2453b758101',
      '3c7cb57c23bfe',
      '201592c4e3910',
      '3fc39a540d553',
      '305edcc714913',
      '375ec87cef1fd',
      '375e2fc0e38be',
      '3750157a8d4ab',
      '3046ffb285dc1',
      '3fd483193e607',
    ],
  ),
  (
    'x',
    0,
    [
      '3fc47f',
      '305141',
      '37405d',
      '37425d',
      '37595d',
      '304541',
      '3fd57f',
      '200f00',
      '354612',
      '289846',
      '26e111',
      '350c46',
      '325554',
      '201aa9',
      '3fcaef',
      '304fb8',
      '3752ed',
      '374846',
      '375111',
      '304846',
      '3fd157',
    ],
  ),
];

List<String>? _asRows(List<List<bool>>? square) => square
    ?.map(
      (row) => BigInt.parse(
        '1${row.map((dark) => dark ? 1 : 0).join()}',
        radix: 2,
      ).toRadixString(16),
    )
    .toList();

void main() {
  group('a QR code', () {
    for (final (text, mask, rows) in _known) {
      test('of $text is the one another program makes', () {
        expect(_asRows(qrSquare(text, only: mask)), rows);
      });
    }

    test('is of the bytes of the text, up to what the largest one drawn '
        'takes', () {
      expect(qrSquare('é' * 90), hasLength(53));
      expect(qrSquare('${'é' * 90}a'), isNull);
    });

    test('without a mask is one of the eight, the one easiest to read', () {
      final eight = [
        for (var m = 0; m < 8; m++) _asRows(qrSquare('x', only: m)),
      ];
      expect(eight, contains(equals(_asRows(qrSquare('x')))));
    });
  });
}
