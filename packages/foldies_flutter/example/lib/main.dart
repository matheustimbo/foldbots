import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import 'bench.dart';
import 'many.dart';
import 'settings.dart';

void main() => runApp(const Gallery());

class Gallery extends StatefulWidget {
  const Gallery({super.key});

  @override
  State<Gallery> createState() => _GalleryState();
}

class _GalleryState extends State<Gallery> {
  var _theme = GalleryTheme.values.asNameMap()[askedTheme] ?? GalleryTheme.dark;
  var _reduced = askedReduced;
  var _measuring = only == 'bench';

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Dobrinhas',
    debugShowCheckedModeBanner: false,
    theme: _theme.data,
    home: Scaffold(
      body: SafeArea(
        child: switch (only) {
          _ when _measuring => const Align(alignment: Alignment.topLeft, child: Bench()),
          'sheet' => const Align(alignment: Alignment.topLeft, child: Sheet()),
          _ => ListView(
            padding: const EdgeInsets.all(16),
            children: [
              if (only == null) ...[
                const Title('Dobrinhas'),
                Wrap(
                  spacing: 8,
                  children: [
                    for (final theme in GalleryTheme.values)
                      ChoiceChip(
                        label: Text(theme.title),
                        selected: theme == _theme,
                        onSelected: (_) => setState(() => _theme = theme),
                      ),
                    FilterChip(
                      label: const Text('Movimento reduzido'),
                      selected: _reduced,
                      onSelected: (on) => setState(() => _reduced = on),
                    ),
                    ActionChip(
                      label: const Text('Medir'),
                      onPressed: () => setState(() => _measuring = true),
                    ),
                  ],
                ),
                Featured(reducedMotion: _reduced ? true : null),
              ],
              if (only == null || only == 'catalogue')
                Catalogue(theme: _theme, reducedMotion: _reduced ? true : null),
              if (only == null) Strips(theme: _theme, reducedMotion: _reduced ? true : null),
              if (only == null || only == 'many') ...[
                const Title('Cinquenta de uma vez'),
                Many(reducedMotion: _reduced ? true : null),
              ],
            ],
          ),
        },
      ),
    ),
  );
}

class Title extends StatelessWidget {
  const Title(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 24, bottom: 8),
    child: Text(text, style: Theme.of(context).textTheme.titleMedium),
  );
}

/// One big bot, and a button for everything that can happen to it.
class Featured extends StatefulWidget {
  const Featured({super.key, this.reducedMotion});

  final bool? reducedMotion;

  @override
  State<Featured> createState() => _FeaturedState();
}

class _FeaturedState extends State<Featured> {
  final _face = FoldieController();
  final _field = GlobalKey();
  final _text = TextEditingController();
  var _bot = byTemperament.first;
  var _state = FoldieState.idle;
  final _held = <FoldieModifier>{};
  bool _typing = false;
  var _memory = emptyComposer;
  var _bored = BoredomStage.none;
  final _sinceTouched = Stopwatch()..start();
  Timer? _pause;
  late final Timer _clock;

  @override
  void initState() {
    super.initState();
    _clock = Timer.periodic(const Duration(seconds: 1), (_) {
      if (_state != FoldieState.idle) return;
      final stage = boredom(_sinceTouched.elapsed, _bot.look.temperament, demo: true);
      if (stage == BoredomStage.seek) _face.react(FoldieReaction.seek);
      if (stage != _bored) setState(() => _bored = stage);
    });
  }

  @override
  void dispose() {
    _clock.cancel();
    _pause?.cancel();
    _text.dispose();
    super.dispose();
  }

  void _touched() {
    _sinceTouched.reset();
    if (_bored.index >= BoredomStage.drowsy.index) _face.react(FoldieReaction.wake, force: true);
    if (_bored != BoredomStage.none) setState(() => _bored = BoredomStage.none);
  }

  Offset? _caret() {
    final box = _field.currentContext?.findRenderObject() as RenderBox?;
    if (box == null) return null;
    final x = (12.0 + 9 * _text.text.length).clamp(0, box.size.width - 4).toDouble();
    return box.localToGlobal(Offset(x, box.size.height / 2));
  }

  void _onType(String text) {
    _touched();
    final added = text.length - _memory.text.length;
    final edit = composerEdit(_memory, text);
    _memory = edit.memory;
    for (final reaction in edit.reactions) {
      _face.react(reaction, force: true);
    }
    if (added > 180) _face.react(FoldieReaction.pastedLong, force: true);
    if (mentionedNames(text, [_bot.name]).isNotEmpty) _face.react(FoldieReaction.mentioned);
    _face.lookAt(_caret, const Duration(milliseconds: 1500));
    if (!_typing) setState(() => _typing = true);
    _pause?.cancel();
    _pause = Timer(const Duration(milliseconds: 900), () {
      setState(() => _typing = false);
      if (text.trim().isNotEmpty) _face.react(FoldieReaction.typingPause);
    });
  }

  void _send(String text) {
    if (text.trim().isEmpty) return;
    _face.react(FoldieReaction.received, force: true);
    if (isThanks(text)) {
      Timer(const Duration(milliseconds: 250), () => _face.react(FoldieReaction.thanked));
    }
    _text.clear();
    _memory = emptyComposer;
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      const Title('Em destaque'),
      SizedBox(
        height: 240,
        child: Center(
          child: Listener(
            onPointerDown: (_) => _touched(),
            child: Foldie(
              controller: _face,
              look: _bot.look,
              state: _state,
              name: _bot.name,
              size: 200,
              reducedMotion: widget.reducedMotion,
              modifiers: {
                ..._held,
                if (_typing) FoldieModifier.typing,
                if (_bored == BoredomStage.drowsy) FoldieModifier.drowsy,
                if (_bored == BoredomStage.asleep) FoldieModifier.asleep,
              },
            ),
          ),
        ),
      ),
      _chips([
        for (final bot in byTemperament)
          ChoiceChip(
            label: Text('${bot.name} · ${ptBR.temperaments[bot.look.temperament.index].name}'),
            selected: bot == _bot,
            onSelected: (_) => setState(() => _bot = bot),
          ),
      ]),
      TextField(
        key: _field,
        controller: _text,
        decoration: InputDecoration(hintText: 'Mensagem para ${_bot.name}'),
        onChanged: _onType,
        onSubmitted: _send,
      ),
      const Title('Estados'),
      _chips([
        for (final state in FoldieState.values)
          ChoiceChip(
            label: Text(ptBR.states[state.index].name),
            selected: state == _state,
            onSelected: (_) => setState(() => _state = state),
          ),
      ]),
      const Title('Reações'),
      _chips([
        for (final reaction in FoldieReaction.values)
          ActionChip(
            label: Text(ptBR.reactions[reaction.index].name),
            onPressed: () => _face.react(reaction, force: true),
          ),
      ]),
      const Title('Modificadores'),
      _chips([
        for (final modifier in FoldieModifier.values)
          FilterChip(
            label: Text(ptBR.modifiers[modifier.index].name),
            selected: _held.contains(modifier),
            onSelected: (on) => setState(() => on ? _held.add(modifier) : _held.remove(modifier)),
          ),
      ]),
    ],
  );

  Widget _chips(List<Widget> chips) => Wrap(spacing: 8, runSpacing: 4, children: chips);
}

/// Every shape in every state, and every value of every part, in a list's size and large.
class Catalogue extends StatelessWidget {
  const Catalogue({super.key, required this.theme, this.reducedMotion});

  final GalleryTheme theme;
  final bool? reducedMotion;

  Widget _face(FoldieLook look, FoldieState state, double size, String name) => Padding(
    padding: const EdgeInsets.all(8),
    child: Foldie(
      look: look,
      state: state,
      name: name,
      size: size,
      reducedMotion: reducedMotion,
      attention: FoldieAttention.none,
      gestures: FoldieGestures.none,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final plain = family[6].look.copyWith(cheek: FoldieCheek.plain, eyes: FoldieEyes.oval);
    final parts = <String, List<(String, FoldieLook)>>{
      ptBR.partTitles.paint: [
        for (final v in FoldiePaint.values) (ptBR.paints[v.index], plain.copyWith(paint: v)),
      ],
      ptBR.partTitles.eyes: [
        for (final v in FoldieEyes.values) (ptBR.eyes[v.index], plain.copyWith(eyes: v)),
      ],
      ptBR.partTitles.mouth: [
        for (final v in FoldieMouth.values) (ptBR.mouths[v.index], plain.copyWith(mouth: v)),
      ],
      ptBR.partTitles.cheek: [
        for (final v in FoldieCheek.values) (ptBR.cheeks[v.index], plain.copyWith(cheek: v)),
      ],
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final size in [24.0, 42.0, 104.0]) ...[
          Title('Estados a ${size.round()} px'),
          for (final bot in family)
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final state in FoldieState.values) _face(bot.look, state, size, bot.name),
                ],
              ),
            ),
        ],
        for (final MapEntry(key: title, value: looks) in parts.entries) ...[
          Title(title),
          Wrap(
            children: [
              for (final (label, look) in looks)
                Column(
                  children: [
                    _face(look, FoldieState.idle, 104, label),
                    Text(label, style: TextStyle(color: theme.muted)),
                  ],
                ),
            ],
          ),
        ],
      ],
    );
  }
}

/// The channel activity strip with few and many bots.
class Strips extends StatelessWidget {
  const Strips({super.key, required this.theme, this.reducedMotion});

  final GalleryTheme theme;
  final bool? reducedMotion;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      const Title('Atividade acima do campo'),
      for (final n in [1, 3, 7, 9, 120])
        ColoredBox(
          color: theme.card,
          child: Padding(
            padding: const EdgeInsets.all(8),
            child: FoldieStack(
              background: theme.card,
              reducedMotion: reducedMotion,
              bots: [
                for (var i = 0; i < n; i++)
                  (
                    id: '$i',
                    name: family[i % 8].name,
                    look: family[i % 8].look,
                    state: i == 0 ? FoldieState.asking : FoldieState.working,
                  ),
              ],
            ),
          ),
        ),
    ],
  );
}

/// Still faces on a grid of 120 px, for tool/compare to lay over the TypeScript ones.
class Sheet extends StatelessWidget {
  const Sheet({super.key});

  @override
  Widget build(BuildContext context) => SizedBox(
    width: 1200,
    height: 1440,
    child: Stack(
      children: [
        for (final (row, bot) in family.indexed)
          for (final state in FoldieState.values)
            for (final (size, top) in [(104.0, row * 120.0), (24.0, 960 + row * 60.0)])
              Positioned(
                left: state.index * 120 + 8,
                top: top + 8,
                child: FoldieStill(look: bot.look, state: state, name: bot.name, size: size),
              ),
      ],
    ),
  );
}
