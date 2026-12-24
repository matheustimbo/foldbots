import 'package:flutter/widgets.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../../theme/theme.dart';

/// Who the owner talks to, beside the conversation on the widest windows: `Panel.tsx`.
class PanelScreen extends StatelessWidget {
  const PanelScreen(this.channelId, {super.key});
  final ChannelId channelId;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.fold.color.listBackground,
      border: Border(
        left: BorderSide(color: context.fold.color.border, width: Sizes.border),
      ),
    ),
    child: const SizedBox.expand(),
  );
}
