import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/said.dart';
import '../../words/words.dart';

// The whole of what a request asks, by kind: `RequestDetail.tsx`. Facts, which the service checked, stand on their own;
// what the bot says of itself stands under the bot's name. Nothing is cut, and every character that could hide or
// reorder the rest is written out.

/// What a request asks. [questions]: the fields of its questions, or the answers of its only one, which the letter
/// makes: they are the owner's to fill in.
class RequestDetailView extends StatelessWidget {
  const RequestDetailView({required this.request, required this.botName, this.questions = const [], super.key});
  final BotRequest request;
  final String botName;
  final List<Widget> questions;

  @override
  Widget build(BuildContext context) {
    final claims = t.request.claims;
    final reason = request.reason;
    final why = reason == null ? null : (claims.reason, Said(inFull(reason.value)) as Widget);
    Widget? claimed(List<(String, Widget)?> rows, {List<Widget> before = const []}) => switch (rows.nonNulls.toList()) {
      [] when before.isEmpty => null,
      final rows => Claims(botName: botName, rows: rows, before: before),
    };
    return switch (request.detail) {
      RunCommand(:final command, :final directory, :final destination) => _Parts([
        Facts(
          heading: t.request.command,
          facts: [FactBox(child: Exact(command.value))],
        ),
        claimed([
          if (directory != null) (claims.directory, Exact(directory.value)),
          if (destination.isNotEmpty) (claims.destination, Dotted([for (final part in destination) Exact(part.value)])),
          why,
        ]),
      ]),
      ReadFiles(:final paths) => _Parts([
        Facts(heading: t.request.reads(paths.length), facts: [for (final path in paths) _File(path.value)]),
        claimed([why]),
      ]),
      ChangeFiles(:final files) => _Parts([
        Facts(
          heading: t.request.changes(files.length),
          facts: [for (final file in files) _File(file.path.value, file)],
        ),
        claimed([why]),
      ]),
      AppPermission(:final app, :final action) => _Parts([
        claimed([_app(context, app), (claims.use, _action(action)), why]),
      ]),
      AppAccess(:final app, :final action) => _Parts([
        claimed([_app(context, app), (claims.access, _action(action)), why]),
      ]),
      Questions() => _Parts([
        claimed([why], before: questions),
      ]),
      RequestDetailUnknown() => _Parts([
        Text(t.request.unknownKind, style: TextStyles.body),
        claimed([why]),
      ]),
    };
  }

  static (String, Widget) _app(BuildContext context, ClaimedName? app) => (
    t.request.claims.app,
    app == null ? Text(t.request.noApp, style: TextStyle(color: context.talk.support)) : Said(inFull(app.value)),
  );
  static Widget _action(ClaimedAction action) => Said(inFull(action.value));
}

class _Parts extends StatelessWidget {
  const _Parts(this.parts);
  final List<Widget?> parts;

  @override
  Widget build(BuildContext context) =>
      Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 10, children: parts.nonNulls.toList());
}

/// A command or a path: every character in its stored order, left to right.
class Exact extends StatelessWidget {
  const Exact(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) => Text(
    exactly(text),
    style: TextStyles.command,
    // Its lines are as tall as those of the text around it.
    strutStyle: StrutStyle.fromTextStyle(TextStyles.body),
    textDirection: TextDirection.ltr,
  );
}

/// Parts one after the other, with a point between them that is in none: a name cannot pass for two of them.
class Dotted extends StatelessWidget {
  const Dotted(this.parts, {super.key});
  final List<Widget> parts;

  @override
  Widget build(BuildContext context) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    children: [
      for (final (at, part) in parts.indexed)
        if (at == 0)
          part
        else
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const ExcludeSemantics(
                child: Padding(padding: EdgeInsets.symmetric(horizontal: 8), child: Text('·')),
              ),
              Flexible(child: part),
            ],
          ),
    ],
  );
}

class FactBox extends StatelessWidget {
  const FactBox({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.talk.background,
      borderRadius: const BorderRadius.all(Radius.circular(10)),
    ),
    child: Padding(padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10), child: child),
  );
}

class _File extends StatelessWidget {
  const _File(this.path, [this.change]);
  final String path;
  final FileChange? change;

  @override
  Widget build(BuildContext context) => FactBox(
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 8,
      children: [
        PicIcon(Pic.file, size: 17, color: context.talk.support),
        Expanded(child: Exact(path)),
        if (change case FileChange(:final added, :final removed))
          Semantics(
            label: t.request.lines(added, removed),
            excludeSemantics: true,
            child: Text('+$added −$removed', style: TextStyles.command),
          ),
      ],
    ),
  );
}

/// What the service knows it will run or touch.
class Facts extends StatelessWidget {
  const Facts({required this.heading, required this.facts, super.key});
  final String heading;
  final List<Widget> facts;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: heading,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 6,
      children: [
        ExcludeSemantics(
          child: Text(heading, style: TextStyles.note.copyWith(color: context.talk.support)),
        ),
        ...facts,
      ],
    ),
  );
}

/// What only the bot says. [before] come before the rows.
class Claims extends StatelessWidget {
  const Claims({required this.botName, required this.rows, this.before = const [], super.key});
  final String botName;
  final List<(String, Widget)> rows;
  final List<Widget> before;

  @override
  Widget build(BuildContext context) {
    final small = TextStyles.note.copyWith(color: context.talk.support);
    final says = t.request.says(isolate(botName));
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: says,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 6,
        children: [
          ExcludeSemantics(child: Text(says, style: small)),
          ...before,
          for (final (label, value) in rows)
            MergeSemantics(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(label, style: small),
                  DefaultTextStyle.merge(style: TextStyles.body, child: value),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
