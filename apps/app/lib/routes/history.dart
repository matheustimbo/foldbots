/// The steps the device's back undoes: the browser's own on the web, a list in memory elsewhere.
abstract interface class PageHistory {
  String get hash;

  /// What this entry holds: the hash of the entry before it, when the app went from there.
  String? get cameFrom;

  void push(String hash, {required String cameFrom});
  void replace(String hash, {required String? cameFrom});

  /// To the entry before. The listener hears when it is there.
  void back();

  /// Calls [moved] when the place changes by [back], by the device's back, or by an address typed over
  /// this one. Not by [push] or [replace].
  void listen(void Function() moved);
}
