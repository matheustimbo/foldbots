// Must fail analysis with argument_type_not_assignable, twice: ids are distinct types.
import 'package:t3_bots_client_contract/t3_bots_client_contract.dart';

void rename(BotId bot) {}

void main() {
  rename(ChannelId('ch_1'));
  rename('bot_1');
}
