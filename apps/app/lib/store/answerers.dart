import 'dart:convert';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../platform/device.dart';
import 'memory.dart';

/// Who answers in a channel, of the bots that are in it now.
@immutable
final class Answering {
  const Answering({required this.all, required this.chosen, required this.isLost});
  final List<Bot> all;

  /// As the channel has them. Empty: all of them answer, unless [isLost]. All of [all] when only the chosen are left: a
  /// bot that comes in later does not answer.
  final List<Bot> chosen;

  /// The owner chose some, and none of those is there any more. Nothing goes until they say who answers.
  final bool isLost;

  List<BotId>? get to => chosen.isEmpty ? null : [for (final bot in chosen) bot.botId];

  @override
  bool operator ==(Object other) =>
      other is Answering && listEquals(other.all, all) && listEquals(other.chosen, chosen) && other.isLost == isLost;
  @override
  int get hashCode => Object.hash(all.length, chosen.length, isLost);
}

/// Whom the owner chose to answer in each channel, and for whom each message was. The service tells neither, so both are
/// kept on this device, by their ids alone.
final class Answerers extends ChangeNotifier {
  Answerers(this._device) {
    _seen = _device.read(choiceKey);
    _chosen = _choicesIn(_seen);
    _sent = _sentIn(_device.read(sentKey));
  }

  static Answerers of(BuildContext context) => PageMemory.of(context).one(() => Answerers(ThisDevice.of(context)));

  static const choiceKey = 'foldbots.answerers';
  static const sentKey = 'foldbots.sent-to';

  /// How many messages it knows for whom they were: the newest ones.
  static const _most = 200;

  final ThisDevice _device;
  late Map<ChannelId, List<BotId>> _chosen;

  /// The choices as they were kept when this window last looked. A device that refuses to keep has not those of
  /// [_chosen], so only a change of this one means that another window chose.
  late String? _seen;
  late Map<CommandId, List<BotId>> _sent;

  /// Null where there is nothing to choose: in the conversation of one bot, with a service that sends to all, and in a
  /// channel of one bot with no choice made.
  Answering? among(ClientState state, Channel? channel) {
    if (channel == null || channel.name == null || !sendsToSome(state)) return null;
    final chosen = _chosen[channel.channelId] ?? const [];
    final all = [for (final id in channel.botIds) ?botById(state, id)];
    final there = [
      for (final bot in all)
        if (chosen.contains(bot.botId)) bot,
    ];
    final isLost = chosen.isNotEmpty && there.isEmpty;
    if (all.length < 2 && chosen.isEmpty) return null;
    return Answering(all: all, chosen: there, isLost: isLost);
  }

  /// Only these answer there from now on. Empty: all of them.
  void choose(ChannelId channelId, List<BotId> bots) {
    // Another window may have chosen in another channel meanwhile.
    _takeKept();
    _chosen = {..._chosen}..remove(channelId);
    if (bots.isNotEmpty) _chosen[channelId] = bots;
    _keep(choiceKey, {for (final MapEntry(:key, :value) in _chosen.entries) key.value: _ids(value)});
    _seen = _keptNow(_device.read(choiceKey));
    notifyListeners();
  }

  /// Takes what another window of this device chose since this one looked.
  void catchUp() {
    if (_takeKept()) notifyListeners();
  }

  bool _takeKept() {
    final now = _keptNow(_seen);
    if (now == _seen) return false;
    _seen = now;
    _chosen = _choicesIn(now);
    return true;
  }

  /// [otherwise]: when the device cannot tell now.
  String? _keptNow(String? otherwise) {
    try {
      return _device.stored(choiceKey);
    } on Object {
      return otherwise;
    }
  }

  /// For whom a message was. Null: for all, or this device does not know.
  List<BotId>? sentTo(CommandId? id) => _sent[id];

  /// What goes out now is remembered, and the choice of a channel that is gone is not.
  void look(ClientState state) {
    final fresh = [
      for (final o in state.outgoing)
        if (o.to case final to? when !_sent.containsKey(o.commandId)) (o.commandId, to),
    ];
    if (fresh.isNotEmpty) {
      _sent = {..._sentIn(_storedOr(sentKey)), for (final (id, to) in fresh) id: to};
      for (final id in _sent.keys.take(max(0, _sent.length - _most)).toList()) {
        _sent.remove(id);
      }
      _keep(sentKey, {for (final MapEntry(:key, :value) in _sent.entries) key.value: _ids(value)});
    }
    if (_chosen.isEmpty || state.status != ConnectionStatus.live) return;
    for (final id in [..._chosen.keys]) {
      if (channelById(state, id) == null) choose(id, const []);
    }
  }

  String? _storedOr(String key) {
    try {
      return _device.stored(key) ?? _device.read(key);
    } on Object {
      return _device.read(key);
    }
  }

  void _keep(String key, Map<String, List<String>> value) =>
      value.isEmpty ? _device.forget(key) : _device.keep(key, jsonEncode(value));

  static List<String> _ids(List<BotId> bots) => [for (final id in bots) id.value];
  static Map<ChannelId, List<BotId>> _choicesIn(String? kept) => {
    for (final MapEntry(:key, :value) in _read(kept).entries) ChannelId(key): value,
  };
  static Map<CommandId, List<BotId>> _sentIn(String? kept) => {
    for (final MapEntry(:key, :value) in _read(kept).entries) CommandId(key): value,
  };

  /// What cannot be read is as if it was not there.
  static Map<String, List<BotId>> _read(String? kept) {
    final Object? all;
    try {
      all = jsonDecode(kept ?? '{}');
    } on FormatException {
      return {};
    }
    return {
      if (all is Map<String, Object?>)
        for (final MapEntry(:key, :value) in all.entries)
          if (value is List)
            if ([
                  for (final id in value)
                    if (id is String) BotId(id),
                ]
                case final ids when ids.isNotEmpty)
              key: ids,
    };
  }
}
