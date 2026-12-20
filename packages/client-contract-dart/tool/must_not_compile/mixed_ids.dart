// Must fail analysis: ids are distinct types. `client-contract-check` expects one
// argument_type_not_assignable for each line marked with it.
import 'package:t3_bots_client_contract/t3_bots_client_contract.dart';

void rename(BotId bot) {}

void main() {
  rename(ChannelId('ch_1')); // error: argument_type_not_assignable
  rename('bot_1'); // error: argument_type_not_assignable
}
