import 'package:app/platform/browser_name.dart';
import 'package:flutter_test/flutter_test.dart';

const _mozilla = 'Mozilla/5.0';
const _chrome = 'AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0';
const _mac = '$_mozilla (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)';
const _iPhone = '$_mozilla (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko)';

/// The cases of `apps/web/src/ui/device.test.ts`.
void main() {
  for (final (name, agent, touches) in [
    ('Chrome no Linux', '$_mozilla (X11; Linux x86_64) $_chrome Safari/537.36', 0),
    ('Chrome no Android', '$_mozilla (Linux; Android 10; K) $_chrome Mobile Safari/537.36', 5),
    (
      'Samsung Internet no Android',
      '$_mozilla (Linux; Android 10; K) AppleWebKit/537.36 SamsungBrowser/28.0 Chrome/130.0.0.0 Mobile Safari/537.36',
      5,
    ),
    ('Edge no Windows', '$_mozilla (Windows NT 10.0; Win64; x64) $_chrome Safari/537.36 Edg/140.0.0.0', 0),
    ('Opera no Windows', '$_mozilla (Windows NT 10.0; Win64; x64) $_chrome Safari/537.36 OPR/120.0.0.0', 0),
    ('Firefox no Mac', '$_mozilla (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0', 0),
    ('Safari no Mac', '$_mac Version/26.0 Safari/605.1.15', 0),
    ('Safari no iPad', '$_mac Version/26.0 Safari/605.1.15', 5),
    ('Safari no iPhone', '$_iPhone Version/26.0 Mobile/15E148 Safari/604.1', 5),
    ('Chrome no iPhone', '$_iPhone CriOS/140.0.0.0 Mobile/15E148 Safari/604.1', 5),
    ('Chrome no Chromebook', '$_mozilla (X11; CrOS x86_64 14541.0.0) $_chrome Safari/537.36', 0),
    ('Navegador', '', 0),
    ('Navegador no Linux', 'Something (Linux)', 0),
  ]) {
    test(name, () => expect(browserName(agent, touches: touches), name));
  }
}
