import '../words/words.dart';

/// The first that fits: most browsers also say that they are Chrome or Safari.
final _browsers = {
  'Edge': RegExp(r'\bEdg(?:e|A|iOS)?/'),
  'Opera': RegExp(r'\bOPR/|\bOPT/'),
  'Samsung Internet': RegExp(r'\bSamsungBrowser/'),
  'Firefox': RegExp(r'\bFirefox/|\bFxiOS/'),
  'Chrome': RegExp(r'Chrome/|\bCriOS/'),
  'Safari': RegExp(r'\bSafari/'),
};
final _systems = {
  'iPhone': RegExp(r'\biPhone\b'),
  'iPad': RegExp(r'\biPad\b'),
  'Android': RegExp(r'\bAndroid\b'),
  'Chromebook': RegExp(r'\bCrOS\b'),
  'Windows': RegExp(r'\bWindows\b'),
  'Mac': RegExp(r'\bMacintosh\b'),
  'Linux': RegExp(r'\bLinux\b'),
};

/// What this device calls itself, for the owner to know it by in the list of devices: from what the browser says of
/// itself. An iPad says that it is a Mac, and no Mac has a screen that takes touches.
String browserName(String agent, {required int touches}) {
  String? first(Map<String, RegExp> names) =>
      names.entries.where((each) => each.value.hasMatch(agent)).firstOrNull?.key;
  final browser = first(_browsers) ?? t.device.browser;
  final system = first(_systems);
  if (system == null) return browser;
  return t.device.named(browser, system == 'Mac' && touches > 1 ? 'iPad' : system);
}
