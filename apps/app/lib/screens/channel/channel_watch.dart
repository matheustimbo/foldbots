import 'package:flutter/widgets.dart';

/// What the pages of a channel do whatever page is open: `useChannelPages` of `channel-page.ts`.
class ChannelWatch extends StatelessWidget {
  const ChannelWatch({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => child;
}
