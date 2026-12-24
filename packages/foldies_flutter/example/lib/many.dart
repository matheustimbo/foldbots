import 'package:material_ui/material_ui.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import 'settings.dart';

const _states = <FoldieState>[
  ...[.idle, .working, .idle, .writing, .awaitingApproval, .idle, .thinking, .done, .idle, .paused],
  ...[.working, .idle, .asking, .idle, .error, .rateLimited, .idle, .working, .writing, .idle],
];

/// The fifty of the TypeScript gallery, or the first [count] of them.
class Many extends StatelessWidget {
  const Many({
    super.key,
    this.count = 50,
    this.size = 48,
    this.state,
    this.reducedMotion,
    this.controllers,
  });

  final int count;
  final double size;

  /// The same state for all, or null for the mix.
  final FoldieState? state;
  final bool? reducedMotion;
  final List<FoldieController>? controllers;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 16,
    runSpacing: 16,
    children: [
      for (var i = 0; i < count; i++)
        Foldie(
          key: ValueKey(i),
          controller: controllers?[i],
          look: family[i % family.length].look.copyWith(
            temperament: FoldieTemperament.values[i % 4],
            paint: FoldiePaint.values[i * 3 % 10],
          ),
          state: state ?? _states[i % _states.length],
          name: '${family[i % family.length].name} ${i + 1}',
          size: size,
          reducedMotion: reducedMotion,
        ),
    ],
  );
}
