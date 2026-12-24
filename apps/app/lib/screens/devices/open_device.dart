import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';

/// Stand-in for what the shell should hold: which device the page of devices has open. The React app keeps it in `App`,
/// because the page that shows a new link and the one about a bot in a folder open a device from outside.
ValueNotifier<ClientId?> openDeviceOf(AppRouter router) => _open[router] ??= ValueNotifier(null);

final _open = Expando<ValueNotifier<ClientId?>>('the device that is open');

/// To the devices, with [open] open.
void toDevices(BuildContext context, ClientId open) {
  final router = RouterScope.of(context);
  openDeviceOf(router).value = open;
  router.go(FixedRoute.devices, beside: context.shellWidth.beside);
}
