// Writes lib/src/generated/ from the JSON in packages/foldies/data, which the TypeScript package
// reads too. Usage: dart tool/data.dart [--check]. With --check it writes nothing and fails when a
// generated file is not what this script would write. A key it does not know fails it: the engine
// here would ignore something the TypeScript one does.
import 'dart:convert';
import 'dart:io';

typedef Json = Map<String, Object?>;

final root = File.fromUri(Platform.script).parent.parent.path;

Json read(String name) =>
    (jsonDecode(File('$root/../foldies/data/$name.json').readAsStringSync()) as Json)
      ..remove(r'$schema');

/// A JSON object whose every key must be asked for.
class Obj {
  Obj(Object? value, this.where) : _map = value! as Json;

  final Json _map;
  final String where;
  final _asked = <String>{};

  Object? operator [](String key) {
    _asked.add(key);
    return _map[key];
  }

  Obj obj(String key) => Obj(this[key], '$where/$key');
  Obj? maybe(String key) => this[key] == null ? null : obj(key);
  List<Object?> list(String key) => this[key]! as List<Object?>;
  String num(String key) => number(this[key]);
  Iterable<String> get keys => _map.keys;

  void done() {
    final left = _map.keys.toSet().difference(_asked);
    if (left.isNotEmpty) throw FormatException('$where: unknown ${left.join(', ')}');
  }
}

String number(Object? v) => (v! as num).toString();
String text(Object? v) => "'${v! as String}'";
String vec(Object? v) => '(${(v! as List<Object?>).map(number).join(', ')})';
String color(Object? v) => '0xFF${(v! as String).substring(1).toUpperCase()}';
String pascal(String name) => name[0].toUpperCase() + name.substring(1);

/// `in` is a reserved word in Dart, so every curve takes the prefix.
String ease(Object? name) => 'Ease.ease${pascal(name! as String)}';

String pose(Object? value) =>
    '[${(value! as Json).entries.map((e) => '(Channel.${e.key}, ${number(e.value)})').join(', ')}]';

double endOf(List<Object?> tracks) => tracks.fold(0, (end, t) {
  final last = (((t! as Json)['keys']! as List<Object?>).last! as List<Object?>).first! as num;
  return last > end ? last.toDouble() : end;
});

bool isShape(Object? track) => (track! as Json)['channel'] == 'eyeShape';

String numberTrack(Object? value, String where) {
  final t = Obj(value, where);
  final keys = t.list('keys').cast<List<Object?>>();
  final fallback = t['ease'] ?? 'smooth';
  final fixed = t['fixed'] == true ? ', fixed: true' : '';
  final minSize = t['minSize'] == null ? '' : ', minSize: ${t.num('minSize')}';
  final channel = t['channel'];
  t.done();
  return 'NumberTrack(Channel.$channel, '
      '[${keys.map((k) => number(k[0])).join(', ')}], '
      '[${keys.map((k) => number(k[1])).join(', ')}], '
      '[${keys.map((k) => ease(k.length > 2 ? k[2] : fallback)).join(', ')}]$fixed$minSize)';
}

String shapeTrack(Object? value, String where) {
  final t = Obj(value, where)..['channel'];
  final keys = t.list('keys').cast<List<Object?>>();
  t.done();
  return 'ShapeTrack([${keys.map((k) => number(k[0])).join(', ')}], '
      '[${keys.map((k) => k[1] == null ? 'null' : 'EyeShape.${k[1]}').join(', ')}])';
}

String tracks(List<Object?> all, String where) {
  final numbers = [
    for (final t in all)
      if (!isShape(t)) numberTrack(t, where),
  ];
  final shapes = [
    for (final t in all)
      if (isShape(t)) shapeTrack(t, where),
  ];
  return 'Tracks(${endOf(all)}'
      '${numbers.isEmpty ? '' : ', numbers: [${numbers.join(', ')}]'}'
      '${shapes.isEmpty ? '' : ', shapes: [${shapes.join(', ')}]'})';
}

String cycle(Obj? c) {
  if (c == null) return 'null';
  final all = c.list('tracks');
  if (all.any(isShape)) throw FormatException('${c.where}: a cycle has no eye track in the engine');
  final reduced = c['reducedFrame'] == null ? '' : 'reducedFrame: ${c.num('reducedFrame')}, ';
  final out =
      'Cycle(period: ${c.num('period')}, $reduced'
      'tracks: [${all.map((t) => numberTrack(t, c.where)).join(', ')}])';
  c.done();
  return out;
}

String reducedPose(Obj? r) {
  if (r == null) return 'null';
  final eyes = r['eyes'] == null ? '' : ', eyes: EyeShape.${r['eyes']}';
  final duration = r['duration'] == null ? '' : ', duration: ${r.num('duration')}';
  final out = 'ReducedPose(pose: ${pose(r['pose'])}$eyes$duration)';
  r.done();
  return out;
}

String nullable(String type, Object? name) => name == null ? 'null' : '$type.$name';

String lookFile(Json look, Json v1) {
  final parts = look['parts']! as Json;
  const types = {
    'shape': ('FoldieShape', 'The body.'),
    'paint': ('FoldiePaint', 'The colour.'),
    'eyes': ('FoldieEyes', 'The eyes.'),
    'mouth': ('FoldieMouth', 'The mouth.'),
    'cheek': (
      'FoldieCheek',
      'The extra on the face. Named after the cheek marks of version 1, which it took over from.',
    ),
    'temperament': ('FoldieTemperament', 'How the bot moves.'),
  };
  if (parts.keys.join() != types.keys.join()) throw const FormatException('look.json: other parts');
  final out = StringBuffer(header(['look.json', 'look-v1.json']))
    ..writeln('const lookVersion = ${look['version']};')
    ..writeln('const lookJsonMaxBytes = ${look['maxJsonBytes']};');
  var count = 1;
  for (final MapEntry(:key, :value) in types.entries) {
    final values = (parts[key]! as List<Object?>).cast<String>();
    count *= values.length;
    out.writeln('/// ${value.$2}\nenum ${value.$1} { ${values.join(', ')} }\n');
  }
  out
    ..writeln('/// Every visual combination times every temperament.\nconst lookCount = $count;\n')
    ..writeln('/// What each value of each part of a version 1 look becomes.')
    ..writeln('const lookV1 = <String, Map<String, Enum>>{');
  for (final MapEntry(:key, :value) in (v1['parts']! as Json).entries) {
    final type = types[key]!.$1;
    final map = (value! as Json).entries.map((e) => "'${e.key}': $type.${e.value}");
    out.writeln("'$key': {${map.join(', ')}},");
  }
  return (out..writeln('};')).toString();
}

String keysFile(Json motion, Json geometry) {
  Iterable<String> keys(String of) => (motion[of]! as Json).keys;
  var channel = 0;
  return '''
${header(['motion.json', 'geometry.json'])}
/// What a bot is doing.
enum FoldieState { ${keys('states').join(', ')} }

/// Something that plays once on top of the state.
enum FoldieReaction { ${keys('reactions').join(', ')} }

/// A condition that holds for a while.
enum FoldieModifier { ${keys('modifiers').join(', ')} }

/// How the eyes are drawn; `open` are the look's own.
enum EyeShape { ${(motion['eyeShapes']! as List<Object?>).join(', ')} }

/// The fold's colour; `own` is the bot's colour mixed with white.
enum FoldColor { own, ${(geometry['foldColors']! as Json).keys.join(', ')} }

/// Cubic Bézier easing curves, as CSS cubic-bezier(x1, y1, x2, y2).
enum Ease {
  ${(motion['curves']! as Json).entries.map((e) => '${ease(e.key).substring(5)}(${(e.value! as List<Object?>).map(number).join(', ')})').join(',\n  ')};

  const Ease(this.x1, this.y1, this.x2, this.y2);

  final double x1;
  final double y1;
  final double x2;
  final double y2;
}

/// The index of each channel in a frame's values.
abstract final class Channel {
  ${keys('channels').map((c) => 'static const $c = ${channel++};').join('\n  ')}

  static const names = [${keys('channels').map((c) => "'$c'").join(', ')}];
}
''';
}

String motionFile(Json motion) {
  final m = Obj(motion, 'motion.json')
    ..['units']
    ..['eyeShapes']
    ..['curves'];
  final channels = m.obj('channels');
  final ranges = [for (final c in channels.keys) channels.obj(c)];
  final springs = m.obj('springs');
  String spring(String name) {
    final s = springs.obj(name);
    final out =
        'const ({double k, double c}) ${name}Spring = (k: ${s.num('k')}, c: ${s.num('c')});';
    s.done();
    return out;
  }

  final limits = m.obj('limits');
  final flip = m.obj('flip');
  final blink = m.obj('blink');
  final guided = m.obj('guided');
  final boredom = guided.obj('boredom');
  final reactions = m.obj('reactions');
  final modifiers = m.obj('modifiers');

  String variants(Obj t, Obj pool, String type) {
    final all = t['variants']! as Json;
    final mine = all.entries.where((e) => pool.keys.contains(e.key));
    if (all.keys.any((k) => !reactions.keys.contains(k) && !modifiers.keys.contains(k))) {
      throw FormatException('${t.where}: a variant of nothing');
    }
    return '{${mine.map((e) => '$type.${e.key}: $type.${e.value}').join(', ')}}';
  }

  String each(Obj of, String type, String name, String about, String Function(Obj) write) {
    final items = [for (final key in of.keys) '// $key\n${write(of.obj(key))}'];
    of.done();
    return '/// $about\nconst $name = <$type>[\n${items.join(',\n')},\n];\n';
  }

  final out = StringBuffer(header(['motion.json']))
    ..writeln(
      "import '../engine/motion_types.dart';\nimport 'keys.g.dart';\nimport 'look.g.dart';\n",
    )
    ..writeln('/// The range each channel is held to, by its index.')
    ..writeln('const channelMin = <double>[${ranges.map((r) => r.num('min')).join(', ')}];')
    ..writeln('const channelMax = <double>[${ranges.map((r) => r.num('max')).join(', ')}];\n')
    ..writeln('/// How many reactions play at once.')
    ..writeln('const maxReactions = ${limits['reactions']};\n')
    ..writeln(['pose', 'gaze', 'jelly'].map(spring).join('\n'))
    ..writeln('\nconst flipTrack = ${numberTrack(flip['track'], 'flip')};')
    ..writeln('const double flipEnd = ${endOf([flip['track']])};')
    ..writeln('const double flipSwapAt = ${flip.num('swapAt')};\n')
    ..writeln('const (double, double) blinkInterval = ${vec(blink['interval'])};')
    ..writeln('const blinkTracks = ${tracks(blink.list('tracks'), 'blink')};\n')
    ..writeln('/// The amplitude of small avatars.')
    ..writeln('const double smallAmp = ${m.num('smallAmp')};\n')
    ..writeln('const double longPressMs = ${guided.num('longPressMs')};')
    ..writeln('const double longPressLean = ${guided.num('longPressLean')};\n')
    ..writeln('/// How far a gaze of 1 turns the face, right and down, in box units.')
    ..writeln('const (double, double) gazeFace = ${vec(guided['gazeFace'])};')
    ..writeln('const double tapWindowMs = ${guided.num('tapWindowMs')};')
    ..writeln('const double dragThresholdPx = ${guided.num('dragThresholdPx')};')
    ..writeln('const double scrollThreshold = ${guided.num('scrollThreshold')};\n')
    ..writeln('/// ms without interaction before an idle bot seeks, gets drowsy and sleeps.')
    ..writeln('const (double, double, double) boredomApp = ${vec(boredom['app'])};')
    ..writeln('const (double, double, double) boredomDemo = ${vec(boredom['demo'])};\n')
    ..writeln(
      each(
        m.obj('temperaments'),
        'TemperamentDef',
        'temperaments',
        'By [FoldieTemperament.index].',
        (t) {
          final numbers = ['amp', 'pace', 'spring', 'tapsToDizzy', 'lean', 'patience'];
          final out =
              'TemperamentDef(${numbers.map((n) => '$n: ${t.num(n)}').join(', ')}, '
              'reactions: ${variants(t, reactions, 'FoldieReaction')}, '
              'modifiers: ${variants(t, modifiers, 'FoldieModifier')})';
          t.done();
          return out;
        },
      ),
    )
    ..writeln(
      each(m.obj('states'), 'StateDef', 'states', 'By [FoldieState.index].', (s) {
        final entry = s['entry'] == null ? 'null' : tracks(s.list('entry'), s.where);
        final out =
            'StateDef(pose: ${pose(s['pose'])}, eyes: EyeShape.${s['eyes']}, '
            'mouth: ${nullable('FoldieMouth', s['mouth'])}, fold: FoldColor.${s['fold']}, '
            'cycle: ${cycle(s.maybe('cycle'))}, entry: $entry)';
        s.done();
        return out;
      }),
    )
    ..writeln(
      each(reactions, 'ReactionDef', 'reactions', 'By [FoldieReaction.index].', (r) {
        r['group'];
        final distance = r['distance'] == null ? '' : ', distance: ${r.num('distance')}';
        final out =
            'ReactionDef(duration: ${r.num('duration')}, cooldown: ${r.num('cooldown')}, '
            'tracks: ${tracks(r.list('tracks'), r.where)}, '
            'reduced: ${reducedPose(r.maybe('reduced'))}$distance)';
        r.done();
        return out;
      }),
    )
    ..writeln(
      each(modifiers, 'ModifierDef', 'modifiers', 'By [FoldieModifier.index].', (d) {
        d['group'];
        final extra = [
          if (d['onlyIn'] != null) 'onlyIn: FoldieState.${d['onlyIn']}',
          if (d['fixedGaze'] != null) 'fixedGaze: ${vec(d['fixedGaze'])}',
          if (d['silencesStateCycle'] == true) 'silencesStateCycle: true',
          if (d['statePace'] != null) 'statePace: ${d.num('statePace')}',
        ].map((e) => ', $e').join();
        final out =
            'ModifierDef(pose: ${pose(d['pose'])}, eyes: ${nullable('EyeShape', d['eyes'])}, '
            'cycle: ${cycle(d.maybe('cycle'))}, enter: ${d.num('enter')}, leave: ${d.num('leave')}, '
            'reduced: ${reducedPose(d.obj('reduced'))}$extra)';
        d.done();
        return out;
      }),
    );
  for (final o in [m, springs, limits, flip, blink, guided, boredom]) {
    o.done();
  }
  return out.toString();
}

String geometryFile(Json geometry) {
  final g = Obj(geometry, 'geometry.json');
  if (g['box'] != 100) throw const FormatException('geometry.json: the painter draws in a 100 box');
  final parts = <Obj>[g];
  Obj sub(String key) {
    final o = g.obj(key);
    parts.add(o);
    return o;
  }

  final colors = sub('colors');
  final swell = sub('swell');
  final folds = g.obj('folds');
  final highlight = sub('highlight');
  final stroke = sub('mouthStroke');
  final dot = sub('mouthDot');
  final open = sub('mouthOpen');
  final glasses = sub('glasses');
  final brows = sub('brows');
  final crease = sub('crease');
  final band = sub('band');
  final spot = sub('spot');

  String fold(Object? name) {
    final f = folds.obj(name! as String);
    return 'FoldPlace(toward: ${vec(f['toward'])}, room: ${vec(f['room'])})';
  }

  String each(String key, String Function(Obj) write) {
    final of = sub(key);
    return '[${of.keys.map((k) => '// $k\n${write(of.obj(k))}').join(',\n')},\n]';
  }

  String shape(Obj s) {
    final circle = s.maybe('circle');
    final outline = circle == null
        ? 'CornersOutline([${s.list('corners').map(vec).join(', ')}])'
        : 'CircleOutline(center: ${vec(circle['center'])}, r: ${circle.num('r')}, '
              'wobble: ${circle.num('wobble')}, phase: ${circle.num('phase')})';
    final out =
        'BodyShape(outline: $outline, fold: ${fold(s['fold'])}, foldScale: ${s.num('foldScale')}, '
        'face: ${vec(s['face'])}, eyeGap: ${s.num('eyeGap')}, tilt: ${s.num('tilt')}, '
        'crease: ${s.num('crease')})';
    s.done();
    return out;
  }

  String eye(Obj e) {
    final out = switch (e['kind']) {
      'fill' => 'FilledEye(${text(e['d'])}, highlight: ${e['highlight']})',
      'stroke' => 'StrokeEye(half: ${e.num('half')}, width: ${e.num('width')})',
      final kind => throw FormatException('${e.where}: no eye of kind $kind'),
    };
    e.done();
    return out;
  }

  String mouth(Obj o) {
    final out = switch (o['kind']) {
      'none' => 'NoMouth()',
      'dot' => 'DotMouth()',
      'stroke' =>
        'StrokeMouth(from: ${vec(o['from'])}, control: ${vec(o['control'])}, to: ${vec(o['to'])})',
      final kind => throw FormatException('${o.where}: no mouth of kind $kind'),
    };
    o.done();
    return out;
  }

  String brow(String side) => '(${brows.list(side).map(vec).join(', ')})';
  String paints(String key) => (g[key]! as Json).values.map(color).join(', ');

  final body =
      '''
const geometry = Geometry(
  ink: ${color(colors['ink'])},
  highlightColor: ${color(colors['highlight'])},
  white: ${color(colors['white'])},
  paused: ${color(colors['paused'])},
  paints: [${paints('paints')}],
  foldColors: [0, ${paints('foldColors')}],
  ownFoldWhite: ${g.num('ownFoldWhite')},
  swellSides: ${swell.num('sides')},
  swellEnds: ${swell.num('ends')},
  shapes: ${each('shapes', shape)},
  gazeTravel: ${vec(g['gazeTravel'])},
  eyes: ${each('eyes', eye)},
  highlightCenter: (${highlight.num('cx')}, ${highlight.num('cy')}),
  highlightR: ${highlight.num('r')},
  drawnEyes: [null, ${each('drawnEyes', (e) => 'DrawnEyes(left: ${text(e['left'])}, right: ${text(e['right'])}, width: ${e.num('width')})').substring(1)},
  mouthY: ${g.num('mouthY')},
  mouthWidth: ${stroke.num('width')},
  mouthBend: ${stroke.num('bend')},
  mouths: ${each('mouths', mouth)},
  mouthDotY: ${dot.num('cy')},
  mouthDot: (${dot.num('rx')}, ${dot.num('ry')}),
  mouthOpenRx: ${vec(open['rx'])},
  mouthOpenRy: ${vec(open['ry'])},
  mouthOpenThreshold: ${open.num('threshold')},
  mouthlessSize: ${g.num('mouthlessSize')},
  glassesR: ${glasses.num('r')},
  glassesWidth: ${glasses.num('width')},
  glassesHappyEyes: ${glasses.num('happyEyes')},
  browLeft: ${brow('left')},
  browRight: ${brow('right')},
  browWidth: ${brows.num('width')},
  creaseInk: ${crease.num('ink')},
  bandFrom: ${band.num('from')},
  bandTo: ${band.num('to')},
  bandWhite: ${band.num('white')},
  spot: (${spot.num('dx')}, ${spot.num('dy')}),
  spotR: ${spot.num('r')},
  separation: ${g.num('separation')},
  sleep: [${g.list('sleep').map((z) => '(${text((z! as Json)['d'])}, ${number((z as Json)['width'])})').join(', ')}],
);
''';
  folds.keys.forEach(folds.obj);
  for (final o in [...parts, folds]) {
    o.done();
  }
  return "${header(['geometry.json'])}import '../engine/geometry_types.dart';\n\n$body";
}

String header(List<String> sources) =>
    '// Generated by tool/data.dart from ${sources.map((s) => 'packages/foldies/data/$s').join(' and ')}.\n'
    '// Do not edit; run `dart tool/data.dart`.\n\n';

Future<String> formatted(String source) async {
  final dart = await Process.start(Platform.resolvedExecutable, ['format', '--page-width', '100']);
  final result = dart.stdout.transform(utf8.decoder).join();
  final errors = dart.stderr.transform(utf8.decoder).join();
  dart.stdin.write(source);
  await dart.stdin.close();
  if (await dart.exitCode != 0) throw StateError('dart format: ${await errors}');
  return result;
}

Future<void> main(List<String> args) async {
  final motion = read('motion');
  final geometry = read('geometry');
  final eyes = (geometry['drawnEyes']! as Json).keys.join();
  if ((motion['eyeShapes']! as List<Object?>).join() != 'open$eyes') {
    throw const FormatException('geometry.json draws other eyes than motion.json names');
  }
  final files = {
    'look': lookFile(read('look'), read('look-v1')),
    'keys': keysFile(motion, geometry),
    'motion': motionFile(motion),
    'geometry': geometryFile(geometry),
  };
  for (final MapEntry(key: name, value: source) in files.entries) {
    final file = File('$root/lib/src/generated/$name.g.dart');
    final text = await formatted(source);
    if (!args.contains('--check')) {
      file.writeAsStringSync(text);
    } else if (!file.existsSync() || file.readAsStringSync() != text) {
      stderr.writeln('${file.path} is out of date: run dart tool/data.dart');
      exitCode = 1;
    }
  }
}
