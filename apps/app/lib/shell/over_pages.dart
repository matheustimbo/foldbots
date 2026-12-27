import 'package:flutter/widgets.dart';

import '../screens/add_device/link_watch.dart';
import '../screens/channel/channel_watch.dart';
import '../screens/edit_bot/bot_watch.dart';
import '../screens/edit_bot/leaving.dart';
import '../screens/not_mine/not_mine_watch.dart';
import '../screens/talk/talk_watch.dart';
import '../screens/tasks/task_watch.dart';
import '../screens/update/update_watch.dart';
import '../store/memory.dart';
import '../ui/reactions.dart';

/// What goes on whatever page is open, and for as long as the space is: what `App` of the React app does above the
/// pages. A screen that has to say something after the owner left it does so in its watch, which is in its own folder
/// and stands here once. It listens to the client and the router, and builds only its child.
class OverPages extends StatelessWidget {
  const OverPages({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) => KeepsMemory(
    child: PlaysReactions(
      child: TalkWatch(
        child: ChannelWatch(
          child: BotWatch(
            child: NotMineWatch(
              child: LinkWatch(
                child: TaskWatch(
                  child: UpdateWatch(child: AsksBeforeLeaving(child: child)),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
