//! The central service: it owns the durable state of the owner's spaces, and serves the client contract
//! (`crates/client-contract`, version 5, 6 [with an updater](#updates), 7 [with tasks](#tasks), or 9
//! [with routines](#routines), and from 2 up) to the owner's devices over a WebSocket. It can serve the files of the web app too, over HTTP on the same port. The system
//! that runs the bots stays behind a port ([`engine`]), so this crate names none, and so do the computer they
//! work on ([`computer`]) and what brings a newer version ([`updater`]). Of the computer it has one real end,
//! [`node`], which speaks to our own node service.
//!
//! `foldbots-central` runs it over one configuration file ([`Config`]), which must be its owner's
//! alone (mode 0600) and in a folder that is too (0700): in one of mode 0755 it is refused.
//! It has no engine, so what the owner writes waits. A program that has one calls [`run`] with it, and
//! is the same service over the same file. [`lab`] is an engine with no model, for tests and for trying
//! a client.
//!
//! # The bots
//!
//! The owner declares them in the configuration, or [makes them from the app](#a-bot-made-from-the-app).
//! [`Config`] says what else the configuration holds:
//!
//! ```json
//! {
//!   "store": "/home/ana/.foldbots/central.db",
//!   "listen": "127.0.0.1:4780",
//!   "space": "Casa",
//!   "machine": "torre",
//!   "bots": [
//!     {
//!       "id": "lia",
//!       "name": "Lia",
//!       "job": "Revisora",
//!       "role": "Lê cada mudança antes de ela entrar",
//!       "look": {
//!         "shape": "cat", "color": "grape", "eyes": "moon",
//!         "mouth": "smile", "cheek": "spot", "temperament": "calm"
//!       }
//!     }
//!   ],
//!   "engine": {}
//! }
//! ```
//!
//! `job` may be left out. The service reads the file when it starts, and the file is the truth: in
//! one transaction, before any client connects, the bots of the space become those of the list, beside those
//! made from the app.
//!
//! - A new `id` is a new bot, `idle`, with a channel of its own, in the [first space](#the-spaces).
//! - An `id` the space has gets the name, role, job and look of the file, over a name it got in the
//!   app, and keeps its channels and history.
//! - A bot the file no longer names keeps all of it too, and is `paused`. The engine does not hear of it,
//!   and what it reports is refused as [`Refused::Unknown`](engine::Refused::Unknown). What the owner
//!   writes to it waits, and reaches the engine if the `id` comes back. So does an answer to a request
//!   it left open. Each start says on the standard error how many such bots there are.
//! - A bot whose `id` comes back stays `paused` until an engine reports what it does. `foldbots-central`
//!   alone has none: there the owner sees it paused for good, can write to it, and what they write
//!   waits. A new bot is `idle` there, and does not answer either.
//! - A bot made from the app stays as it is when the file does not name it. Where the two clash, the file
//!   wins: an `id` of the file makes the bot the file's, with its history, and a name of the file gives the
//!   bot of the app the first free one of `Pipa 2`, `Pipa 3`, and so on.
//!
//! The service refuses to start, and changes nothing of the space, in two cases that are more likely a
//! mistake: when an `id` differs from one the space has only in its capitals, and when the file has no
//! `bots` and the space has some. An empty list, `"bots": []`, lets every one go.
//!
//! A list that is wrong anywhere refuses the whole file: more than 50 bots; an `id` that is not 1 to 32 ASCII
//! letters, digits, `-` and `_`, or that two bots share with capitals set aside; a name, a role or a job that
//! is blank, or holds a control character or one that hides or reorders text; a name or a job of two lines; a
//! part of a look that this build does not know; a field it does not know. The reason says which bot, by its
//! place in the list, or which line, and quotes nothing of the list.
//!
//! With `--lab` a file with no `bots` is taken, over a space with bots too: the lab plays every bot the
//! space has, one that left an earlier list included. A list over a space the lab made takes over a bot
//! that has the same `id`, `bot_bento` say, with its history and its channels, and one of those has two
//! bots: "a channel of its own" holds for the bots a list added.
//!
//! Known limits:
//!
//! - Nothing removes a bot of the file from the space, and the contract holds 50 bots and 100 channels. Those
//!   that left the file count, and past either the service does not start.
//! - **A request that a bot left open when it left the file can still be approved.** Its card stays,
//!   the approval is accepted, and it is delivered when the `id` comes back, with no bound in time. An
//!   engine that still holds the request would then run the command, weeks later perhaps.
//! - Once 256 deliveries wait for a bot (`deliveries_waiting`), a message to it is refused as `busy`, and
//!   so is one to a channel it shares with a bot that is served, unless the message names other bots alone. An
//!   answer is still taken. When the bot comes back all of them are delivered, however old.
//!
//! `engine` is for the engine alone. The service hands it over unread ([`EngineSection`]).
//!
//! # A bot made from the app
//!
//! The service owns what a bot is: its name, job, role, look, space, settings and conversation. The computer
//! owns the folder and the program. Neither can write in the other, so `makeBot` goes in four steps, and the
//! thread that serves the clients waits for none of them:
//!
//! 1. The service writes a **wish**, with the bot's new id, its generation, and the command. From here on the
//!    name and a place among the 50 bots are taken.
//! 2. It asks the computer to make the bot, again and again for up to 20 seconds (`computer` of [`Timing`]),
//!    also when the computer is out of reach at first. The computer makes the folder and holds the bot.
//! 3. It writes the bot, its conversation, the notice of the folder, and the answer to the command, in one
//!    transaction. **This is the moment it happened.** Every client hears `botChanged` and `channelChanged`,
//!    then the one that asked hears `botMade`.
//! 4. It tells the computer to keep the bot.
//!
//! A computer that says nothing in its time is `computerUnreachable`: the bot is not there, and the wish
//! stays, marked as off, until the computer took back what it did. A service that starts again asks again for
//! each wish with no result. While the store cannot write what the computer said, the service asks again about
//! that bot, each time after a longer wait, and at the end of the same 20 seconds the wish ends in this way
//! too. The same command sent again, meanwhile or later, hears the one answer.
//!
//! **No bot is born of a removed device.** What it sent and the service had not come to does nothing. A wish of
//! it with no result ends with its removal as one whose time ran out: the computer is not asked again, and
//! takes back what it did. It is so for a device that was forgotten too, and at a start for any wish whose
//! device is no longer authorised. A bot that was in the space before the removal stays, with its notice. A
//! folder that was there before the bot is the owner's, and to take a bot back removes nothing of it.
//!
//! When the two meet, at a start and each time the computer comes back within reach, the service compares
//! what each has ([`computer::Standing`]):
//!
//! | The service has | The computer has it | What happens |
//! |---|---|---|
//! | The bot | `Held` or `Changing` | `keep` |
//! | The bot | `Kept` | Nothing |
//! | The bot | `Leaving` | `take back`, which brings it back: the computer keeps none on the way out |
//! | The bot | `Undoing`, or not at all | A line on the standard error. The bot stays, and cannot work |
//! | A wish with no result | In any way, or not at all | It is asked again. A computer that has the bot and does not make it ([`computer::NotMade::IsThere`]) ends the wish, and what it has is then in the rows of "nothing" |
//! | A wish that is off | `Held` or `Undoing`, or not at all | `take back`, and the wish is forgotten, also when the computer refuses |
//! | A wish that is off | `Kept`, `Changing` or `Leaving` | The wish is forgotten, and the rows of "nothing" hold |
//! | The bot, paused | `Held`, `Kept` or `Changing` | It is stopped, after a `keep` where the computer stops none without it |
//! | The bot, paused | `Leaving` | Nothing. The other rows of the bot hold |
//! | The bot, with a change that waits | In any way, or not at all | Nothing: that change asks by itself, and its end says how the bot is to be |
//! | The bot, with a change that came to nothing | In any way, or not at all | It is had again as before the change, and paused if it is |
//! | A bot that was removed | In any way, or not at all | `forget`, after what the computer wants before it. Once the computer said it is gone, only if it has the bot all the same |
//! | Nothing | `Held` or `Undoing` | `take back` |
//! | Nothing | `Kept` or `Leaving` | `stop`, and a line on the standard error. **Nobody deletes it**: an old copy of the store may have come back |
//! | Nothing | `Changing` | `keep`, and then `stop` and its line: the computer stops none with a change still open |
//!
//! The service asks for nothing that the computer refuses in that state ([`computer`] has that table). A
//! refusal all the same is told on the standard error as one. A `take back` can be refused in any state but
//! `Kept`: something of the bot stays, as while a session of it runs, or it cannot go back. **Nothing keeps
//! the wish for that.** What the computer still has is then in the rows of "nothing", so the next meeting asks
//! again, and until one succeeds the bot has its folder there.
//!
//! **When the two have a bot in different folders**, which is in different generations, the rows of the bot do not
//! hold. One that is `Changing` to the generation after the service's is on a move that the service knows
//! nothing of, and is taken back. Any other is stopped, after a `keep` where the computer stops none without it,
//! with a line on the standard error: an old copy of the store or of the computer's records came back, and the
//! bot would work where the owner does not see it. Nothing of it is deleted.
//!
//! ## Edited, paused, resumed and removed
//!
//! What only the service holds changes in the one transaction of the command: a name, a job, a role, a look,
//! whether the bot asks first, and which model it has. The last two are refused as `botWorking` while the bot
//! is at a turn. **What the computer holds too goes in four steps, as a new bot does**, and so does a removal:
//!
//! 1. The service writes the change, with the command. A bot has one at a time: another that needs the
//!    computer is `busy` meanwhile, and `computerUnreachable` while the last one is being taken back.
//! 2. It asks the computer for the part that can be undone, for up to the same 20 seconds: to change what the
//!    bot may publish, to have it in another folder, or, for a removal, to stop it.
//! 3. It writes the change, its events and the answer in one transaction. **This is the moment it happened.**
//! 4. It tells the computer that this is for good: to keep the change, or to let the bot go.
//!
//! No answer in that time is `computerUnreachable`: nothing changed, and the computer is asked to have the bot
//! as before until it does. A kill at any step ends in one of the two: the bot is as it was, or it is gone. A
//! device that is removed has its open change end so too.
//!
//! **A pause does not wait for the computer.** From its commit on nothing is delivered to the bot, no request
//! of it can be approved, and its engine is told to stop what it does ([`Engine::runs`](engine::Engine::runs),
//! [`Engine::pauses`](engine::Engine::pauses)). The computer is told to stop the bot after, whenever it is in
//! reach. What the owner wrote stays in the store in its order, up to 256 messages (`waitingFull`). What the
//! engine had taken and not begun waits there, and [`Body::Resumed`](engine::Body::Resumed) goes to it before
//! anything else once the bot is resumed. An approval that had not reached the bot is dropped. An answer in words
//! waits too: the engine hands it to the bot even when nobody waits for it any more
//! ([`Engine::deliver`](engine::Engine::deliver)). The bots of the file are paused and resumed in the same way,
//! and no computer is asked about them.
//!
//! **A removed bot** has its rows still: its conversation is read as before, and nothing can be written in it.
//! What waited for it is dropped, its open requests end as `taskCancelled`, and nothing its engine reports is
//! taken any more. Its name is free, and its id is never used again. Its folder stays where it is.
//!
//! ## Another folder
//!
//! An `editBot` with a `folder` has the bot begin again there: it knows no word that was said before, in its own
//! conversation or in a channel. The generation of a bot counts its folders from 1. It goes with every question
//! to the computer, which keeps what the bot remembers by it, and to the engine ([`engine::AppBot`]). The
//! computer is asked for the next one ([`computer::Computer::go_to`]), and takes back by the one before. The
//! folder is chosen by the rules of a new bot, and all of the edit is made or nothing of it. To choose the
//! folder it has is no move, and takes nothing from the bot.
//!
//! It is refused as `botWorking` while the bot is at a turn. One that begins after that look is cut, and is no
//! reason to refuse any more: the bot is in its new folder by then. **Nothing is delivered from step 1 on**, until
//! the bot is there or back. In the transaction of step 3 the service also:
//!
//! - ends what the bot asked and what it was writing, and drops what the owner allowed there;
//! - counts all that was said in its channels as heard, and takes it out of the messages that wait for the bot;
//! - leaves the notice of a folder that existed, as for a new bot. A bot with 20 of them is refused first, as
//!   `noticesFull`;
//! - writes [`Body::Moved`](engine::Body::Moved), which goes to the engine before anything else: what that
//!   had taken and the bot did not answer goes on in the new folder.
//!
//! The conversation stays to be read, and so do the old folder and all that is in it. A paused bot goes too, and
//! stays paused.
//!
//! No frame and no line of this service holds a folder's real path. The computer gives the one from the
//! owner's home on, and an answer with another is no answer. A real path without its first `/` looks the same
//! as one from the home on: that the computer gives none is for its adapter to hold ([`computer::Made`]). Of
//! what the computer says of a folder only the contract's words go on, and only the bots of the space, and
//! those on the way to it, are named. A folder of any other bot is `openOnly` in the list and `cannotWork` when
//! it is asked for: `takenByBot` always goes with the bot's id.
//!
//! **What no bot of the app gets.** At each meeting, before anything else, the service tells the computer its own
//! places: the folder of the store, the configuration, the folder of the page, the folder of the two files of
//! [the updater](#updates), the folder of the program that runs, and what the engine keeps. A link on the way
//! to one of them is followed, and the folder that holds it is told too: a bot there could have it lead
//! elsewhere by the next start. Only on the way to the page there is none, because one refuses the start.
//!
//! **What the state lists.** An [`Ability`](client_contract::Ability) is there when the computer says that it
//! can and this service does its part: `makeBots`, and `existingFolders`, `asksFirst`, `editBots`, `pauseBots`,
//! `removeBots` and `changeFolder` with it. Whether a
//! bot asks first is for the engine to hold, which hears it before the bot's first message
//! ([`Engine::runs`](engine::Engine::runs)). `channels` and `spaces` ask nothing of the computer, and come with
//! `makeBots` all the same: without it no bot can be put in another space. What a channel takes of an engine is
//! in [`Engine::deliver`](engine::Engine::deliver). The others are not there:
//!
//! - `publishOnItsOwn`: the rule has no effect on the computer yet.
//! - `tasks`, without [`Options::tasks`]: the three commands of version 7 are `notOffered`. See [Tasks](#tasks).
//! - `routines`, without [`Options::routines`]: the nine commands of version 8 are `notOffered`. See
//!   [Routines](#routines).
//!
//! `foldbots-central` has no computer to ask ([`computer::OutOfReach`]), and neither has a program whose
//! `prepare` names no node service ([`Prepared::node`]), as when that one's file takes no bots from the app. The
//! state then lists nothing and says nothing of a computer, because the bots of the file work, and "out of reach"
//! would say that they do not.
//!
//! **The notice of a folder.** A bot made in a folder that existed carries one, on every device. Whoever holds
//! a device could do that to read the folder. So a newer notice waits behind the older, the device that left
//! one cannot dismiss it, and it stays when the bot or the device goes. A bot holds 20.
//!
//! # Updates
//!
//! With an `update` section in the configuration, a device can ask for a newer version of FoldBots:
//!
//! ```json
//! "update": { "folder": "/home/ana/foldbots-test/update" }
//! ```
//!
//! The service turns the command into an order in the file `asked` of that folder, reads the updater's file
//! `state`, and tells every device. `docs/update-files.md` is the page of the two files. The service runs no
//! program, reads no log, and names no place a version comes from. Behind the port ([`updater`]) all of it is
//! [`UpdateFiles`]. Without the section it speaks version 5, no frame differs, and the four commands are
//! `unknownCommand`.
//!
//! **The update stops the service in the middle.** So the run, the device that asked, the notice for the other
//! devices and the order's number are in one transaction, and `asked` is written after it, before anyone hears
//! of the update. A service that starts again reads `state` before it lets anyone in, gives the order again
//! under the same number if nobody answered it, and says how the update ended. An order that the updater took
//! is never given again, also when `state` forgot it.
//!
//! **Which update `state` speaks of** is told by the number of the order that began it (`run_order` and the other
//! keys like it), and for one that was typed at the computer by the time. One is under way only while `run_at` is
//! there: a `changing` without it is the updater that starts a part of FoldBots again, or a `back`, and is told
//! as `idle`. The device, and the time at which it said yes, are the store's. When an update that no device of
//! this store asked for began, how each one ended, and when, are the file's.
//!
//! | What a client asks | What it hears |
//! |---|---|
//! | `lookForUpdate` | `commandAccepted`, and the phase `looking`. `alreadyApplied` while one runs and for a minute after one (`look_every`). One with no answer in a minute (`updater_silent`) failed, and so did one whose updater went, one that was refused or cut off, and one that did not end in 5 minutes (`look_ends_within`) |
//! | `startUpdate` | `commandAccepted`, and the phase `fetching`, before the updater answered. When the updater refuses it, or did not read it in 10 minutes (`update_taken_within`), the update ends as `failed`: with `interrupted`, or with why it needs the computer. It counts as none of the three failures. One that is too busy is asked again every 5 seconds for 2 minutes |
//! | `startUpdate`, when several things are wrong | `updateOpen`, `offerGone`, `needsComputer`, `computerUnreachable`, then `busy`: a look runs, the device began 5 updates in the last hour, or all of them began 20. The updates of a removed device do not count |
//! | `leaveUpdate` | Nothing until the updater answered, because it alone knows whether the change began: then `commandAccepted` and `leaving`, or `updateChanging`. After a minute (`updater_answers`) `computerUnreachable`, and the order still holds: if the updater takes it later, the update is left, and the same command sent again hears so. Never `busy` |
//! | `leaveUpdate`, when the updater did not read the order to begin | `commandAccepted` and `leaving` at once, also while the updater is away |
//! | `leaveUpdate`, for another run than the open one | `notFound`, or `alreadyApplied` when it was the last one left |
//! | `dismissUpdateNotice` | It takes away the one notice this device sees. Its own is `invalid`. For any other it is `alreadyApplied` |
//! | Any of the first three, with nobody to ask or no number left | `computerUnreachable`. The state lists no `updates` then, and keeps what was known |
//!
//! - **An order that nobody read begins nothing later.** The order to leave takes its place in `asked`, for a device
//!   or, after the 10 minutes, for the service itself. The update is over a minute (`updater_silent`) after that
//!   order is seen there, so one that the updater read just before is told as it goes. While `asked` cannot be
//!   written and the order to begin stands in it, the update stays open. A service that starts and finds an older
//!   wish does not give it again.
//! - An order has a number greater than the last in the store, than `order`, and than the one in `asked`, but for one
//!   there that the updater would ignore. When `order` is more than a million above the last in the store, no
//!   number is given and none is kept: the state lists no `updates`, and the log says what to type.
//! - While an update is in `changing`, a command that writes hears `busy`: if the new version goes back, its store
//!   goes too. `remove` at the terminal takes nobody out then, and says so. A `back` typed there is no update,
//!   and takes the devices out in that time. What the bots write in those moments, and a device that pairs, are
//!   still taken and can be lost.
//! - The updater is heard once a second while something is under way. Otherwise every 10 seconds the service looks
//!   whether `state` is another file, or an old one, and reads it only then. A client that reads the state or
//!   sends one of the first three commands has it read too, and so does a stop in the middle of an update: the
//!   clients hear `changing` before their connections end.
//! - When the updater goes or comes back, every connection ends with `goingAway`, because no event changes the
//!   abilities. A client that connects again reads them anew. It is gone when `state` is missing, was not
//!   touched for a minute, or is not the plain file of the owner's alone that the page describes. One that is
//!   there and not whole changes nothing for a minute, and then nobody is there. It is never taken for `idle`.
//! - **Nothing of `state` reaches a client as it is written there**, but its times and its sentences. A fixed word
//!   goes through a table and comes out as the contract's, or as `unknown`. The ids of versions and offers are
//!   MACs. A sentence that holds something like a path, an address, a commit or a line of a log is left
//!   out, and counts in `moreChanges`.
//! - A phase begins at least a second after the one before, and nothing begins before the end it came after. The
//!   updater's times are of whole seconds, so a time can be a second or two ahead of the clock. One that was still
//!   to come when it was heard is told as of then.
//! - The notice stays until another device dismisses it, also when its own device is removed, and for 30 days
//!   (`update_notice_life`). A state holds two: the oldest, and the oldest of another device than that one's.
//! - Three updates to one offer that failed or went back make it `needsComputer`. Those that were left do not
//!   count, and an update that ended well forgets the count. Of two reasons `historyChanged` is told.
//! - Going back brings back the store as it was before the change. In that copy the update is under way, and
//!   `state` says how it ended, so every device hears that. What was written in between is gone: a notice
//!   dismissed after the change is there again.
//! - A version that somebody changed at the computer, with no update that says so, takes `last` and `left` away.
//!   The notices stay.
//!
//! # The spaces
//!
//! The owner has 1 to 20 spaces, and each bot and each channel is in exactly one. All of them are in the one
//! store, with one history and one `seq`. Below, and in the names of this crate, "the space" is all that the
//! store holds, whichever of the owner's spaces it is in.
//!
//! **The first space** is the oldest of those there are. A new store has one, with the name that `space` has in
//! the configuration, which is not read again: a name given in the app stays. It is the first by its age, and
//! not by its name: one that is renamed is the first still, and one made later never becomes it while it is
//! there. Once it is removed the next oldest is the first. Three things go by it:
//!
//! - A bot of the configuration is put in the space that is the first when its `id` comes, since the file has
//!   no word for a space. It stays there. It holds the space as any other bot, also once it left the file. A
//!   bot of the app whose `id` the file takes over stays in the space where the owner made it.
//! - A client older than version 5 knows of one space. It reads the first one's name, and sees every bot and
//!   every channel under it. It learns a new name when it next reads the state: `spacesChanged` is of a kind it
//!   does not have, and it keeps it as unknown.
//! - The conversations of removed bots go to it when their space is removed.
//!
//! What each command does, in one unit of work, with `spacesChanged` and the whole list to every client:
//!
//! | Command | Refused, in this order |
//! |---|---|
//! | `makeSpace` | `invalid` for a blank name, `nameTaken`, `tooMany` past 20 |
//! | `renameSpace` | `notFound`, `invalid`, `nameTaken`. To the name it has it is accepted, and no event says so |
//! | `removeSpace` | `notFound`, `spaceNotEmpty` for one with a bot or a channel, or the only one |
//!
//! Capitals, accents and extra spaces make no other name, as for a bot. A bot and a space may have the same.
//!
//! **A bot on its way holds no space.** Nobody sees it there yet, so its space can be removed. The bot is then
//! not made, and the computer takes back what it did. Whoever asked for it hears `notFound` once the computer
//! made it. When the computer does not make it, the answer is the computer's, as for any bot:
//! `computerUnreachable` when it says nothing in its time. A service that starts again asks for this bot too, and
//! ends it in the same way.
//!
//! **A channel takes only bots of its own space.** The store itself refuses another when it comes to the
//! channel, whichever command adds it. It does not look again when a bot or a channel moves to another space.
//! Only the removal of a space moves any: the removed bots left in it, each with its conversation.
//!
//! **Which space is on the screen is the device's own to remember.** No command says it, and the service sends
//! every event to every client, of whichever space it is.
//!
//! # Channels
//!
//! Each bot has its own conversation, which has no name and nobody else in it. The owner makes others, each with
//! a name and 2 to 8 bots of one space, those of the configuration too. With the conversations of the bots there
//! are at most 100. What each command does, in one unit of work:
//!
//! | Command | Refused, in this order |
//! |---|---|
//! | `makeChannel` | `invalid` for a blank name, `notFound` for the space, `invalid` for fewer than 2 bots or one twice, `notFound` for a bot, `invalid` for one of another space, `nameTaken` in that space, `tooMany` |
//! | `editChannel` | `notFound`, `invalid` for a bot's own conversation, for nothing to change and for a blank name, and the rest as above. To what it is already it is accepted, and no event says so |
//! | `removeChannel` | `notFound`, `invalid` for a bot's own conversation |
//!
//! **Who answers.** The bots that `to` names, or all of them. The service looks for no name in the text.
//!
//! **What a bot hears.** The owner's message to it, and with it what was said there to others since the last one
//! ([`Shared`](engine::Shared)): by the other bots, and by the owner to other bots alone. A text that a bot is
//! still writing comes with the next message after it ended. One that ended cut comes as far as it went. All of
//! it is fixed in the unit of work that takes the owner's message, so a delivery that is repeated is the same.
//! It is 32,768 characters at most, the newest, and the engine is told when there was more. Nothing that was
//! said before the bot came goes to it, nor what began before that, nor what is said once it left. What a bot
//! hears in one channel is not put in its conversation in another, but its own tools can reach it: its folder and
//! its home are one, for all its channels. **No bot is
//! given a turn by another**: only a message of the owner's is delivered.
//!
//! **Who leaves** stops there: what it asked there ends as `taskCancelled`, what it was writing there as
//! `stopped`, and what waited for it there is dropped. What it does elsewhere goes on. That it left is
//! itself a delivery ([`Body::Left`](engine::Body::Left)), before all others, so a kill does not leave the bot
//! at work in a channel it is not in. It is so for each bot of a channel that is removed. A bot that is removed
//! leaves its channels. One that has a single bot left, or none, stays and can be read. With none, a message
//! there is `notFound`, and an edit can put bots in it again.
//!
//! **A removed channel** is out of the app with its commit, and its name is free. What was said and asked there
//! is deleted after that, 500 of each at every tick, and a kill only delays the rest. Its text can stay in the
//! list of recent events until those are dropped.
//!
//! # Tasks
//!
//! **Off unless [`Options::tasks`] says that the engine tells of turns.** Then the state lists the ability `tasks`,
//! `welcome` says version 7, and what follows holds. Without it the service writes down none of it, answers
//! `notOffered` to the three commands, and refuses each [`Began`](engine::Report::Began),
//! [`Steps`](engine::Report::Steps) and [`Ended`](engine::Report::Ended) as `Unknown`.
//!
//! **A message becomes a task** when the bot gives steps in its turn. The service writes down a turn for each bot
//! that a message goes to, in the unit of work that takes the message, and for each new try, with the delivery of it.
//! The turn goes once its end is heard. So whatever is said later of an old try, or twice, changes nothing.
//!
//! | The turn of the task | What the service does | A try the owner sees |
//! |---|---|---|
//! | `Completed`, with no step undone | `done` | |
//! | `Completed`, with steps undone | Waits for the owner (`stepsLeft`). The turn of what they write there meanwhile goes on with the task, also when the bot gives no steps in it | No |
//! | `Failed`, `Cut` | A new try after 1 minute, and after the second one that ends so, after 5 (`task_tries`). After the third the task `failed`: `botFailed` or `interrupted`, by how the last one ended | Yes |
//! | `Failed`, `Cut`, with the computer out of reach | A new try once it is back (`serverOffline`) | No |
//! | Any of those or `Stopped`, of a bot that was paused in it, or that the computer was asked to change | A new try once the bot may work | No |
//! | `Stopped` otherwise | `cancelled`: somebody stopped it on the computer | |
//! | `Cut`, of one that the bot never came to | A new try at once: the conversation it waited in is gone. From the fourth in a row on, as any other `Cut` | No, and then yes |
//! | `Limit` | A new try after 1 hour (`task_limit`) | No |
//! | `LimitHeld` | Nothing: the engine goes on with the turn by itself, and says `Began` then. A `Limit` after it begins the hour | No |
//! | `Held` | The word that the bot may work ([`Body::Resumed`](engine::Body::Resumed)), unless the owner paused it. So it is for what the owner writes while the steps left wait for them. The turn goes on being the same | |
//!
//! **A new try** is a [`Body::GoOn`](engine::Body::GoOn), with the number after the last one used. There is none before
//! the end of the try before it was heard, so no two are at work. Each wait is written down, is by the space's
//! [age](#what-it-promises), and goes on after a restart. It counts only while the service runs.
//!
//! **A turn that was cut** stays until its new try is made, or the task ends: an engine can go on with it by itself after
//! all. When it says so before that, by `Began`, by steps the service does not have, or by an end, the new try is called
//! off, and the turn is the try that was announced. Otherwise the turn is stopped in the unit of work that makes the try,
//! as one at the usage limit is. A turn counts one try at most, however often it is cut.
//!
//! **The usage limit.** Some engines go on by themselves after it. So the turn stays until the hour is over. When the
//! engine says meanwhile that the turn began again, holds it (`LimitHeld`), or ended, there is no new try. Steps alone
//! do not say that it goes on, because an engine that starts gives them once more. Otherwise the service stops
//! that turn ([`Body::Stop`](engine::Body::Stop)) in the same unit of work that makes the try, and hands the stop over
//! first. The hour of a turn begins once, also when the engine says
//! again that it began.
//!
//! **After a start, and once the computer is back,** the engine has 1 minute (`task_heard`) to say what became of such a
//! turn meanwhile, before its new try.
//!
//! **A bot that moves** has its task go on in the new folder. What the bot had not answered goes along, and is the same
//! turn there. So a turn that ends on the way in any way but `Completed` stays, as one that was cut, counts no try, and
//! has the same minute once the bot is there. When nothing is heard of it, it is stopped, and then comes the new try.
//!
//! **One at a time.** While a task of the bot in a channel did not end, the steps it gives there in the turn of another
//! message are taken and change nothing: that is no task, and the try that waits still comes. So a task ends as `done`
//! only by a turn of its own. The turn of what the owner wrote while the steps left waited for them is one.
//!
//! **More than one answer to the steps left.** Each message that the owner writes while they wait stays an answer to them
//! until its turn ends, in whatever order the engine takes them. What they write while the bot is at one is none. The
//! task goes on with the next answer that the bot comes to: when the one before left steps again, and also in place of a
//! new try when that one ended badly, or all would be done twice. The new try is then called off. **That has a cost:** a
//! next answer without steps leaves the task waiting for the owner, who has to say once more that it is to go on. When
//! the engine holds that answer at the usage limit, the task waits for the limit with it.
//!
//! **Which answer is the later one** the engine says, with [when the bot came to it](engine::BeganAt), and the service never
//! goes by when it hears of that. An answer that goes on, as after the owner's reply to a question, is the latest from
//! then on. Only a later one takes the task from one at work, and only once the bot gives steps in it. Steps go by when
//! the work began in which the bot gave them: those of earlier work never come over later ones, also when an engine
//! that starts tells all once more. An answer that ended well brings the task to its end once all steps are done, also
//! when a later one has it. An engine that does not say when is taken at the order it tells in.
//!
//! **An answer that was cut or met the limit** stays for the task while that is at another one, as the engine can go on
//! with it late. It is stopped before a new try and at the end of the task, and not sooner, as the bot may be at it again
//! already.
//!
//! **An answer that the bot never came to,** as when its conversation is deleted, is not lost. When the bot has no other to
//! come to and the task waits for the owner, there is a new try at once, and it counts none. When the bot
//! does not come to that one either, the next comes as soon, three times in a row at most, and then they count. Each new
//! try brings the words of these answers after those of the first request, as many of the latest as one message can hold.
//!
//! **When the engine's clock is set back,** a new try is still later than all before it, as the service made it after them.
//! An answer of the owner's counts as an earlier one. So the bot does the work, and the task goes on saying that steps are
//! missing. That the owner writes once more does not help until the clock is past where it was. They can cancel the task.
//!
//! **An answer with no time** takes neither the task nor the place of the steps from one that has it, as nothing tells that
//! it is later. The service says in its log that it did not take the steps. It does not refuse them, because an engine
//! tells no more of a turn that is refused, and its end still counts. The engine there is always says when a turn began in
//! which the bot gave steps.
//!
//! **An answer to a task that ended.** When another answer ended it as `done`, the steps the bot gives in this one make no
//! second task. New work that the owner asked for in it is done and is not listed, and when its turn ends badly there is
//! no new try. When the owner cancelled the task, or it failed, the steps make a task of their own: what a bot is at is
//! not hidden.
//!
//! **Steps that are refused**, as `Invalid` or because the space is full, change nothing of the turn. It goes on, and
//! its end counts.
//!
//! **Cancelled**, a task ends at once. Its turn is stopped or taken back, what the bot asked there ends as
//! `taskCancelled`, and an approval on its way is dropped. An answer in the owner's own words is not: it goes to the
//! bot, as with a pause. What another message has the bot do there goes on. The owner's answer
//! [`CancelTask`](engine::Answer::CancelTask) to a request cancels the task that asked. So do the bot's leaving the
//! channel and its removal, before any client hears of those.
//!
//! # Routines
//!
//! **Off unless [`Options::routines`] is set, and [`Options::tasks`] with it.** Then the state lists the ability
//! `routines`, `welcome` says version 9, and what follows holds. A store that has routines keeps them while they are
//! off, and the times that pass meanwhile are found as missed ones.
//!
//! **A run** is a message with the routine as its author and a [task](#tasks) with the routine as its origin, there from
//! the start with the routine's name as its title. Both are written in one unit of work with the run and with the day it
//! uses up. So a kill leaves a time that did not begin, or the whole of its run. The engine gets the message as it gets
//! one of the owner's. A turn that ends as `Completed` ends the task as `done`, also with steps undone: nobody may be
//! there to say go on.
//!
//! **The clock.** Times are those of a wall in the zone of the schedule, from the zones of the system, and from those in
//! this program when the system has none of that name. The service looks every 10 seconds (`Timing::tick`). It writes
//! down the next time of each routine, and what the clock said when it reckoned it.
//!
//! | What happens to the clock | What the service does |
//! |---|---|
//! | A time passed while the service was off or the computer asleep, or out of reach, or under an update | The latest one runs. Those before it are in the history as `computerOff`, as many as it keeps |
//! | It goes forward over the time | The first moment after, also when that is on the next day, which it then uses up |
//! | The time happens twice | The first |
//! | It is set back | The days from there on are to come once more. What did not run on them is no history for now. What ran stays, and neither its moment nor its day gets another run of the schedule |
//! | It is where it was again | The times until there are over, and what did not run is history again |
//! | It was N days ahead for N days, or stays N days behind | Each of those days had its run, so the routine rests for about N days. Then it goes on by itself, and `nextAt` says the true date meanwhile |
//!
//! Nothing says whether a clock that was set back was ahead before or is behind now, so both hold. One that was ahead for
//! a moment leaves every real day to run. One that is behind for a moment repeats none, and brings back no time from
//! before the routine was made or from within a pause, also when it moves more than once. When the clock was ahead and the service sees it right only days
//! later, the times until then did not run.
//!
//! **What keeps a run**, the first that holds: the bot is paused, the space is full, the computer is out of reach, a
//! task of the bot waits at the usage limit, the bot is busy, two runs are at work or about to be. A run whose task stands still, for the owner, a paused bot, the usage limit
//! or the computer, is not among the two, and one that waits for a new try is. So when several go on again at once, more
//! than two can be at work. At its time, a paused bot or a full
//! space ends it as `didNotRun`. With the others it waits, until the day in its zone is over, and then it did not run. A
//! run that waits already goes on waiting when the bot is paused or the space is full. A time that comes while the run
//! before is open did not run: `lastRunAwaitsOwner` when that one waits for the owner's answer, `lastRunOpen` otherwise.
//! Those that wait begin in the order they were due.
//!
//! A bot is busy with any turn of its own that did not end, with a task that did not end, and with a change asked of the
//! computer. **A task that waits for the owner's word on the steps left keeps it only in its own channel,** because a
//! bot has one open task at most in each. It keeps the routine there for as long as the owner says nothing.
//!
//! **Which reason a run gives.** One that begins more than a minute late says what kept it first (`lateWhy`). One that did
//! not run says what kept it last.
//!
//! **After a start, and once the computer is back,** a time that finds the run before open waits 1 minute (`task_heard`),
//! in which the engine can say that it ended.
//!
//! **Three failures of the schedule in a row** pause the routine, and `done` counts from none again. A run that was
//! cancelled, and one the owner began, count as neither. When the owner resumes it, it counts from none.
//!
//! **"Run now"** works while the routine is paused, waits for what the others wait for, and uses up no day. While
//! a run is open it is `routineRunOpen`, and in a full space `spaceFull`. So is a new routine there. A change, a pause, its
//! end and a removal are taken.
//!
//! **The words of a run** (`result`) are the first line that is not blank of the last message the bot ended in the
//! turns of the run's own task, cut at 120 characters. What it answered the owner between two of them is not.
//!
//! **Its place.** When the bot leaves the channel or the channel is removed, the routine is paused in the same unit of
//! work, and takes another place. The routines of a bot go before it when it is removed. A removed routine goes with its
//! history, and a run of it that began goes on as a task.
//!
//! **When its bot goes to [another folder](#another-folder),** a time that comes meanwhile waits as `botBusy`, until the
//! bot is there or the day is over. A run that rests goes on in the new folder and has one end, and the move is no
//! failure of it. One that waits for the owner's answer keeps the bot at work, so the edit is `botWorking`. The owner
//! gets out of that with an answer, by cancelling the task, or by pausing the bot, whose run goes on in the new folder
//! once it is resumed.
//!
//! The history keeps the last 100 runs of each routine. The days of its last 100 runs by the schedule are known apart from
//! it, so a clock that goes over more days than that has no day run twice. Nothing removes a routine but the owner.
//!
//! # The files a bot shows
//!
//! An engine reports a file with [`Shows`](engine::Report::Shows): words that say what it shows, and a `source` that
//! only the engine reads. The words are a piece of the message like any other. So a client of an older version, and one
//! that cannot draw the file, shows them. No version and no ability stands before this: the message says `fileCount`,
//! and `readMessageFiles` brings the rest.
//!
//! **How it comes.** The file is written as `coming` in the transaction that writes its words. The service then asks
//! the engine for the bytes ([`Engine::fetch`](engine::Engine::fetch)), two files at once (`files_at_once`), and
//! tries again with longer and longer waits while the engine cannot answer. After 10 minutes of its running
//! (`file_comes_within`) the file is `missing` for good, as `unavailable`. The bytes and `ready` are written in one
//! transaction. So a kill leaves no file that is `ready` without its bytes, and no bytes that no message names.
//!
//! **What is taken.** Only what the bytes say counts, and not a name or a type somebody gave: JPEG, PNG, GIF or WebP, 10 MiB,
//! 16,384 pixels a side and 40 million in all ([`picture`]). An SVG is none of these. The service reads the size that a
//! picture says it has, and decodes none.
//!
//! **Whether the bot may show it is the engine's to judge**, because the service does not know what a path means on the
//! computer. It sends what the engine gives it to every device of the owner's.
//!
//! **Where it is.** In the store, in a table of its own, so one copy of the store has all of it. All files together
//! take 1 GiB at most (`files_bytes`) of the 4 GiB of the space. One more is `noRoom`, and the oldest do not make way
//! for it: what the owner saw stays.
//!
//! **When it goes.** With its bot, as `removed`: the conversation stays to be read, and says so of each file. With its
//! channel, together with the messages. The bytes are deleted 16 files at a time, and nobody can ask for them from the
//! moment of the removal on.
//!
//! **Who gets it.** A device of the owner's, by its own credential in the headers and the file's id in the body, so no
//! address leads to a file and no log of addresses names one. The answer says `application/octet-stream` and
//! `attachment`, and forbids guessing: a file that is also a page, or a script, is never run by a browser that asks this
//! service for it.
//!
//! # The pictures of the owner
//!
//! A device sends each picture with `POST /upload` and gets a reference, which goes in the `attachments` of its next
//! message. The state lists the ability `attachments` for it, whatever version the service says.
//!
//! **What is taken.** What is taken of a bot, and no more than 512 KiB (`UPLOAD_BYTES_MAX` of the contract): the device makes
//! a larger one smaller. The service decodes none and changes no byte, so the place that a photo names is for the
//! device to remove, and ours does.
//!
//! **Who may send one.** A device of the owner's. Its body is the longest that the service reads of a request, and the key is in
//! it, so the credential in the headers is judged before: who has none is refused at once, and takes neither one of the 2
//! places nor any memory. One that has it is judged again with its key, like everybody. From then on the body has the
//! time of an answer (`answered_within`), because a phone may be slow.
//!
//! **Where one waits.** In the table `uploads`, for 24 hours (`upload_life`) and with its device, whichever ends first. 32 wait at
//! once (`uploads_waiting`), and one more takes the place of the oldest, if that one waited for an hour
//! (`upload_kept`). They count for what the files may take. Nobody can ask for one there, not even the device that sent it.
//!
//! **How it gets into a message.** The transaction that writes the message moves the bytes, so a kill leaves a message with all
//! its pictures, or the pictures waiting and no message. The text gets a 📷 for each at its end, which stands for it
//! as the words of a bot do. From there on it is a file like those that a bot shows. It goes with the channel, and with
//! the bot when the conversation is that bot's own.
//!
//! **How a bot gets it.** The engine asks for the pictures of a message ([`Reports::pictures`]) when it delivers it, and not
//! before: a delivery that waits holds none of them. Those of 2 messages are in memory at once (`pictures`), however
//! many bots a message is for. The 📷 are in the text that the bot reads too, so a message
//! without words is not an empty one.
//!
//! # The order of a start
//!
//! 1. The configuration is read and judged, the engine is prepared, and the web app is read whole. A refusal here
//!    leaves nothing.
//! 2. The store's folder is made when it is missing, judged, and locked. A second process over the same
//!    store stops here. A refusal leaves at most the empty folder.
//! 3. The control socket is bound. A refusal leaves the store's file as it was.
//! 4. The store is opened, and moves up to this build's schema. **From here on a refusal leaves the store
//!    moved up.** One for a forgotten list comes next, and then a new store gets its space.
//! 5. The bots of the list are applied, whole or not at all.
//! 6. The port is bound. **A port that is taken is refused with the list already applied.**
//!
//! A refusal at any step takes the socket away, and so does a stop by SIGTERM or SIGINT. SIGHUP and SIGQUIT
//! are not handled: they end the process at once, as a kill does, and leave the socket behind. The next start
//! takes its place.
//!
//! # Who is let in
//!
//! The devices the owner let in, each by its credential, and no one else. The WebSocket opens for them alone.
//! Anyone else gets HTTP 401 before anything of the space, and before the service says whether it has room.
//! The page and the files of the web app hold nothing of the space, and go to whoever reaches the port.
//!
//! A request comes to the credential only when it calls the service by a name of its own (`Host`), so a name
//! someone made to lead here does not, and when it comes from no page or from the service's own, and then
//! only with `web`:
//!
//! | `Host` | Taken when | `Origin` a page must send | What a credential is there |
//! |---|---|---|---|
//! | A name of the loopback, any port | Always, unless a proxy passed it on | `http://` and that same `Host` | The token and the key it was given for |
//! | The host of `address`, with `:443` too when that is its port | `address` is in the configuration | Exactly `address` | The token, if it was given by this name. One given on the loopback needs its key here too |
//! | Any other: the machine's bare name, its `100.x` address, another computer's | Never | | |
//!
//! Any other gets 403, with the owner's cookie too. A program can send any `Origin` or none, so that stops a
//! web page and nothing else. The credential is what stops a program.
//!
//! **Why the key counts on one and not on the other.** A browser gives the loopback's cookie to every program
//! with a page on this computer, whatever its port, and keeps the key apart by port. The cookie of the outside
//! name is `Secure` and `__Host-`, so it goes to that host alone, and Safari clears the key of a page not used
//! for a week and keeps the cookie. So there the key would keep no one out but the owner. A program that caught
//! a loopback cookie may call the service by the outside name itself, which is why the rule goes with where the
//! token was given.
//!
//! **Behind Tailscale.** `address` is for `tailscale serve`, which speaks TLS with the other device and passes the
//! request on to the loopback. Two of the headers it sets are read, only to refuse, before the route and the
//! credential are looked at. A program of this computer can write any of them, so none lets anyone in:
//!
//! - `Tailscale-Funnel-Request`: it came from the internet. 403, by any name.
//! - `X-Forwarded-Host` beside a name of the loopback: Tailscale passes on the `Host` its caller wrote, so
//!   another device claimed to be this computer. 403.
//!
//! **Both hold only where Tailscale passes HTTP on**: `--https`, which is what it does unasked, and `--http`.
//! With `--tcp` and `--tls-terminated-tcp` it passes bytes on and sets no header, so what comes from the tailnet,
//! or through Funnel from the internet, looks like a program of this computer, and the credential alone keeps it
//! out. The owner is told never to use those two for the service.
//!
//! The service never runs a `tailscale` command. The owner's steps are in `docs/install.md`. Another proxy that
//! passes on a loopback name and does not set `X-Forwarded-Host` would hide where a request came from: the
//! credential is then all that keeps it out. Put none before the service.
//!
//! | Kept out | By |
//! |---|---|
//! | Another account of this computer | The credential. The store, the configuration and the control socket are their owner's alone |
//! | A bot in its jail | It does not reach the loopback (`crates/jail`), and has no credential |
//! | A page of another origin, or of another port of this computer | The exact `Origin`, and `SameSite=Strict` |
//! | A page of another computer of the tailnet | The exact `Origin` alone. A browser takes the two for one site, and sends it the cookie |
//! | A page that puts the app in a frame | `frame-ancestors 'none'` |
//! | Who finds a link later | A link works once and for 5 minutes, and a restart ends it |
//! | Who has a copy of the store | It holds the SHA-256 of a credential, not the credential. **It does hold the key of the approval tokens and all of the space** |
//! | Another device of the tailnet | The credential, and the `Host` it calls |
//! | The internet, through Funnel turned on by mistake | The header Funnel sets, and in its TCP modes the credential alone |
//!
//! **It does not keep out a program that runs as the owner.** Such a one can read the browser's cookies, or ask
//! the control socket for a link of its own. **Nor does it keep out a program served by this same machine name on
//! another port of `tailscale serve`**, which a browser sends the cookie to: put none there that is not trusted.
//!
//! The service binds to loopback and refuses any other address, with `address` too. An Android emulator's own
//! name for this machine, `10.0.2.2`, is refused as well: run `adb reverse tcp:<port> tcp:<port>`, and
//! connect to `127.0.0.1:<port>` inside it.
//!
//! The key approval tokens are made with lies in the store, in plain bytes. The file is its
//! owner's alone (mode 0600), and that is all that guards it: whoever can read the file can forge
//! an approval of any request, and a key that is lost is lost with the whole database.
//!
//! # What it promises
//!
//! - **An acknowledged command is on the disk.** A command's effect, its events, the memory of its
//!   id, and what the bots must be told commit in one SQLite transaction. The events and the reply
//!   leave after the commit.
//! - **A command applies once.** The service remembers each client's command ids, with a digest of
//!   the command and how it was answered. How long is counted by the time the service has run, not
//!   by the wall clock: setting the clock, or a machine that slept, makes it forget nothing early.
//! - **A `seq` is given once.** The counter lives in the store and moves in the same transaction as
//!   the event. Every connection gets the same events, from its `welcome` on.
//! - **After a crash** the service starts from the last commit. What was being written then ends as
//!   `messageFailed` with the reason `serviceRestarted`, because no one is writing it now, and a bot that was
//!   thinking, working or writing is `paused` until its engine reports again.
//! - **The engine gets every message and answer of the owner at least once, per bot and channel, each kind in
//!   order and the answers first.** What it does not take for one channel does not hold back another. They
//!   wait in the store until it takes them. **It may get the same one twice, with the same id**: after a
//!   crash, or when it took one and the service did not hear so in time. The engine must recognize the id and
//!   act once; the service cannot do that for it.
//! - **An engine can ask what the service holds of a message** ([`Reports::message`]), and the answer
//!   is what is on the disk. So after a crash of either side it sends what is missing, and the text is
//!   there whole, once. Only what stood in the one message that was cut is sent again: that message stays,
//!   marked as failed. [`Written`](engine::Written) says how.
//! - **It can ask which requests of a bot are open** ([`Reports::open_requests`]), and closes those the
//!   bot no longer waits on. A request that ended never opens again.
//! - **No client gets a frame its decoder refuses.** What an engine reports is checked against the
//!   contract's bounds first. A request that does not fit is denied whole, never cut.
//!
//! # How it works
//!
//! One thread owns the store and runs one job at a time ([`Step`]). Jobs wait in lanes: one for
//! each connection, one for each bot, one for the house. The thread takes one job of each lane in
//! turn. So a command at the front of its lane waits for at most one job of each other lane,
//! however many jobs those hold: that is the bound on what one client or bot can cost another.
//!
//! There are only so many lanes, because a connection gives its seat back only once the thread
//! has seen the last of its jobs, not when its socket closes. A client that hangs up and comes
//! back finds its seats taken (`tooManyConnections`) until then. So at most 64 lanes are connections', 8 of
//! them one client's, and each holds at most 18 jobs: 16 commands, the first `hello`, the end.
//!
//! Once a connection is ending, what it still had queued is dropped, and nothing of it applies.
//! This holds whoever ends it: a client that hung up or was cut, a `hello` that was refused, a
//! service that stops. A client learns that a command applied only from its reply, so it sends
//! again, under the same id, whatever got none. A frame no one can decode and a late `hello` are
//! the exception: the connection starts to end only after the commands before them are answered.
//!
//! The store is SQLite through `rusqlite`, with the C library built in. This crate holds no
//! `unsafe`, and `rusqlite` is the least of it that could be found: a thin wrapper with a safe
//! interface over the most tested embedded database. `sqlx` binds the same C library under a pool
//! and a runtime this one thread has no use for, and the databases written in Rust that speak SQL
//! were not at a stable release. The file is locked while the service runs, so a second process
//! stops with an error; one folder holds one open store. The schema has versions, and each step up
//! commits whole. A file that is not a store, or one of a newer version, is left as it was.
//!
//! # What the contract leaves to the service
//!
//! | Question | Here |
//! |---|---|
//! | How a client connects | WebSocket at `/service`, one contract frame in each text message, with the subprotocols the contract gives. An upgrade at `/`, where every client of this repository connected before, opens the same. Before, an upgrade at any path opened; another path now gets HTTP 404 |
//! | Who a client is | A device the owner let in. The service stores the SHA-256 of its key and of its credential. On the loopback neither opens anything alone: 401. By the outside name the credential does. A device let in again with the same key keeps its `clientId` |
//! | Which origins connect | With `web`, that of the service's own page by the name it was called, compared whole. Without it, none. Another, or two at once, gets HTTP 403. A client that sends none is not a browser, and brings its credential in `Authorization` |
//! | Versions served | From 2 up. Every client is told the service speaks 5, 6 with an `update` section, 7 with [tasks](#tasks), or 9 with [routines](#routines), also when no computer or no updater can be asked: what is closed is said by `abilities`, which changes with them, and not by the version. What takes an ability that the state does not list is `notOffered`. A second `hello` is welcomed again. An older client is sent the same frames: what it does not know, it ignores |
//! | A command before `hello` | `helloFirst`. A resend under that id hears it again, after `hello` too, for as long as the id is remembered. A read is not remembered, so the same one sent after `hello` is answered |
//! | What is wrong with a command, when several things are | `helloFirst`, then `invalid` for a short id, then `idReused`, then what the command itself finds. For an answer to a request: `notFound`, `requestEnded`, `unknownCommand` for an answer it does not know, `notOffered`, `notShown`, then `invalid` when the replies do not fit the questions |
//! | How long a command id is remembered | 48 hours of the service running, up to 100,000 for one client. A read or a `hello` is not remembered: it changes nothing |
//! | A client whose memory is full | It still reads, says `hello`, marks as read, dismisses the notice, cancels a task, looks for an update and leaves one, answers requests, dismisses the notice of a routine, and removes a channel, a space or a routine. None of these does more when it comes twice, so they apply without being remembered: sent again, an answer finds `requestEnded` in place of `alreadyApplied`, and the removal of a channel or a space `notFound`. A post, a new name, a new bot, an edit, a pause and its end, a new channel or space, the start of an update, and a routine that is made, changed, paused, resumed or run are `busy`, until the oldest commands are forgotten |
//! | A resent read | Read again, now |
//! | The id of a read or a ping, used again for another command | Not noticed, and the contract allows it: neither is remembered, since neither changes anything, so nothing can take effect twice. The other command applies |
//! | A resent command that was rejected | The same rejection |
//! | A `ping` | `commandAccepted`, from the core, so the answer says that commands are served. It counts in the connection's limits like any command, changes nothing, and is not remembered |
//! | What is blank | What the contract's `is_blank` says, for a post, a name, and the owner's own words |
//! | A post | Blank text is `invalid`. With a picture the text may be blank. One that waits for no message of this device is `notFound`, and one named twice is `invalid`: see [The pictures of the owner](#the-pictures-of-the-owner). It goes to the bots that `to` names, or to every bot of the channel without one. A bot named twice, or not of the channel, is `invalid`. In a channel whose bots were all removed it is `notFound`. Past what may wait for a bot it is `waitingFull` when that bot is paused, and `busy` when it is not |
//! | A file a bot shows | Its words and the file are in one message: the ninth file, or one whose words do not fit, begins the next. How it comes and goes is in [The files a bot shows](#the-files-a-bot-shows) |
//! | A message a bot writes | Counts as unread, and shows on the home screen, once it ends, complete or failed. A text longer than a message holds goes on in the next one, up to 64; a longer one fails as `tooLong`. One with no new piece for 10 minutes fails as `silent` |
//! | Why a message failed | `stopped` when the engine says so, `unreadable` for a piece that is not text or is over 256 KiB, `tooLong`, `spaceFull`, `silent`, and `serviceRestarted`. One that failed under version 2 of the service has no reason |
//! | A request's place | After the channel's newest message when the bot asked, one being written included. It is kept with the request, and never changes |
//! | The requests that ended | Kept, and read in pages of 32. Of those that ended under version 2, the ones whose opening event the store still held when it moved up came back; the others are not listed |
//! | A read marker | A move back, or to where it is, is accepted, and no event says so |
//! | A new name | A blank one is `invalid`, and one that another bot has, or is about to have, is `nameTaken`. Capitals, accents and extra spaces make no other name. The same one is accepted, without an event. That of a bot of the file lasts until the service starts again, when the name in the file takes its place |
//! | A new bot, when several things are wrong | `unknownCommand` for a value this build does not know, `notOffered`, `invalid` for a blank name, job or role or a job of two lines, `notFound` for a space that is not there, `nameTaken`, `tooMany`, `computerUnreachable` when the computer has 50 to take back, `busy` when its id cannot be remembered, and then what the computer says |
//! | A folder in which the program does not run | `folderRefused` with `cannotWork`. The computer's own words stay on it |
//! | A dismissal of several notices | All or none. One that names nothing, a bot twice, or one that the device left itself is `invalid` |
//! | A bot that was removed | Its conversation and its notices are read as before. Every command that changes a bot or writes to it is `notFound`, and one more removal is `alreadyApplied`. It is told of in its own space, and in the first one once that is gone. It keeps no space from being removed. One the store does not have is known by the notices it left, and is `notFound` without any |
//! | A paused bot | It shows as `paused`, whatever its engine reports. The text of a turn that ends late is still taken |
//! | A role, when the job changes | The role goes with it when the two were the same text, and stays when it was another |
//! | An approval token | 48 bytes: a random nonce, and an HMAC of it with the request's and the client's ids under the store's own key. The service keeps none, and each works until its request ends |
//! | The notice after time away | Made when the first client is welcomed after none was connected for 30 minutes and something happened. It counts the bots' messages, the tasks done, requests, and failures since, those of messages and of tasks together, and replaces the one before. Dismissing another notice, or one dismissed already, is accepted as `alreadyApplied` |
//! | Version 1's `answerAuthorization` | `notFound`: no bot opens one |
//! | An event no client was there for | Never sent later. A client that connects reads the state. The store keeps the newest 10,000 for its own record |
//! | A reply the store could not record | `busy` |
//!
//! # What it serves over HTTP
//!
//! | Request | Answer |
//! |---|---|
//! | `GET /service` | The WebSocket. 426 when it is no upgrade, and then, in this order: 403 for an origin that may not connect, 401 with the reason (`EntryRefused`) without the credential of a device, 400 without the contract's subprotocol |
//! | `GET /`, `GET /pair` | The page, `index.html`, never cached. An upgrade at `/` opens the WebSocket |
//! | `GET /<a file of the build>` | The file. One in `assets` whose name carries a hash may be cached for good. Any other is asked for again each time |
//! | The same, with an `If-None-Match` that names what the file is now | 304, with no body |
//! | The same, of a file that is no longer the one the service read at its start, or that cannot be opened now | 503, never cached, and which of the two |
//! | `POST /pair` | Lets a device in, with `web` or without. The statuses are the contract's (`EntryRefusal`) |
//! | `POST /session` | 204 for an authorised device, 401 with the reason for another |
//! | `POST /file` | [A file a bot shows](#the-files-a-bot-shows): 200 with the bytes. 401 as `/session`, 404 when it is not there, did not come or went, and 503 while 4 are on their way (`downloads`) |
//! | `POST /upload` | [A picture of the owner's](#the-pictures-of-the-owner): 200 with its reference. 401 without a credential, before the body is read. 413 past 512 KiB, 415 for what is no picture, 507 when 32 wait that came within the hour or the files have no room, and 503 while 2 are on their way (`uploads`) or the version changes |
//! | One of these four, from an origin that may not connect | 403 |
//! | One of the first three, with a body past 1 KiB (`entry_body`) | 413 |
//! | `/pair` or `/session`, with a right code or credential, while 16 such wait for the store (`entries`), or when the store fails | 503. It says nothing of the device |
//! | Another method on one of these | 405, with those it has |
//! | Anything else | 404 |
//! | A `Host` that is no name of the service, or two | 403, whatever it asks for |
//! | What came through Funnel, or by a loopback name through a proxy | 403, whatever it asks for |
//! | A first line and headers past 16 KiB, or more than 100 headers | 431 |
//! | Bytes that are no HTTP request | 400 |
//!
//! The files are those of the folder that `web` names in the configuration. Without it only the
//! WebSocket is there. The service reads the whole folder when it starts, and finds a request among the names
//! it saw then. So no request leads to another file. It does not start when the folder holds more than 2,048
//! files (`web_files`) or 128 MiB (`web_bytes`), or no `index.html`. Nor does it when the folder, anything in it, or a folder on
//! the way to it belongs to someone other than its user and root, can be written by others, or is a
//! link. Only a folder on the way may be open to others, and only with the sticky bit, as `/tmp` is.
//!
//! A build of 16 MiB or less (`web_held`) stays in memory, and one that changes later is served as it was. Of a
//! larger one only the page stays. The rest is read from the disk each time, 64 KiB at once, through the
//! folder that was opened at the start and through no link. A file that is not the one read at the start (its
//! device, inode, size, or the time of its last write or change of state is another) is not served: it gets the 503,
//! and one that changes on its way is cut before its end, so no client takes it for whole. The standard error
//! says why at the first file that is not served, once for those that changed and once for those that could not
//! be opened, as with too many files open. **So put a new build in a folder of its own, or
//! start the service again after a change.**
//!
//! Each file but the page has an `ETag`, the SHA-256 of what is sent. A client that has the file sends it back
//! and gets the 304.
//!
//! The service compresses nothing. A build may bring compressed forms of a file `x` beside it, named
//! `x.<the first 16 hex digits of the SHA-256 of x>.br` or `.gz`. The service sends one to a client that takes
//! it, brotli before gzip, with an `ETag` of its own. One made of another `x` is a form of nothing.
//!
//! The page says where the service is in a `meta` element, which whoever serves the page fills in. The
//! service writes `/service` there, when the build left it empty.
//!
//! Every answer, an upgrade and a refusal included, carries `Content-Security-Policy`,
//! `Referrer-Policy: no-referrer` and `X-Content-Type-Options: nosniff`. The policy lets the page load
//! scripts, styles, fonts and images from its own origin alone, open a WebSocket to its own host (`ws:` on the
//! loopback, `wss:` by the outside name), and be in no frame. Nothing inline runs. What a build needs beyond
//! that it gets, by what is in the folder and not by its name:
//!
//! | The build has | The policy |
//! |---|---|
//! | A `.wasm` file | Has `'wasm-unsafe-eval'`, and no `font-src`: such an engine draws the letters itself |
//! | A page that names a manifest | Has `manifest-src 'self'` |
//! | A page with an empty `<meta name="foldbots-nonce">` | On the page alone, lets a style in that carries the nonce, or that is empty. The service makes a new nonce for each answer and writes it there |
//!
//! A connection carries one request, and ends with its answer. A client that takes a file has the time
//! it needs, as long as it goes on taking bytes, with no pause of 30 seconds (`takes_within`), and 60
//! seconds (`close_within`) once the kernel has the last of it. One that takes longer is reset. A
//! refusal is given 2 seconds (`close_hurried`). The service reads at most 16 KiB of what a client sends
//! behind its request, so one that sends a large body may lose the answer. A stop waits for no file.
//!
//! # The owner's devices
//!
//! `foldbots-central pair` prints a link and its QR code, and waits until a device uses it. With `address` it
//! prints one for this computer and one for another device, with the same code, and the QR code is the
//! second. A device that asks for a link hears the address beside the code. A link works once, for 5 minutes.
//! `foldbots-central devices` lists who is in, and `remove <id>` and `remove --all` take them out. Every
//! program that calls [`run`] has these commands under its own name.
//!
//! They find the service by themselves, and say on the standard error which configuration it was started with
//! and where its store is. One that runs keeps a link to its configuration in
//! `~/.local/state/foldbots/running`, whichever program started it, and takes it away when it stops. The link
//! says where its store is too, so one whose configuration changed since it started is found all the same. One
//! whose store's folder was moved while it runs is not: the list has the old place. One that was killed leaves
//! its link, and is not taken for one that runs: the command asks at its socket. When none runs, or more than
//! one, or one in the list cannot be asked, the command does nothing and says what to type.
//!
//! `--store <folder>` names a service by the folder its store is in now, and nothing is looked for. The
//! commands name it so themselves, since that is where the service listens. `--config <file>` names the one
//! whose store that file names today. When another that was started with the same file still runs, the
//! command does nothing and names each by its store: a device the owner takes for removed could else stay in.
//! Nor does it when the list is there and cannot be read.
//!
//! **Known, and not cured: a file reached by a link that leads elsewhere since.** The list keeps where the link
//! led when the service started. With `current` leading to `v1`, a service started with `current/central.json`,
//! `current` then turned to `v2`, whose file names another store, and a second service started with the same
//! words, `remove --all --config current/central.json` asks the second alone. It says "There was no device."
//! and ends with 0, while the device stays in the first. Without an option the command names both, and
//! `--store` asks the one that is meant.
//!
//! The list is there whatever `XDG_STATE_HOME` says: the service and the terminal may have different ones. That
//! folder is its user's alone, and no one else may be able to change a folder on the way to it: they could lead
//! the owner to another service. A service that cannot have it so, or has no home folder (`HOME`), says why when
//! it starts, and runs all the same. The commands do not see it: when another is in the list, they ask that one.
//!
//! They reach the service by a Unix socket, `control.sock` in the
//! store's folder, which is its owner's alone. It takes 4 callers at
//! once, each with one line of 4 KiB that has 5 seconds to come, and none of another user.
//!
//! **The service does not start when it cannot have that socket.** Two stores that a build before it opened
//! are refused for this, and the error says what to do:
//!
//! - One below a folder that others can write to and that is not sticky, as a umask of 002 makes them
//!   (0775). Someone else could put a socket of theirs in the place of this one. Close the folder the error
//!   names: `chmod g-w,o-w <folder>`.
//! - One at a path with no room for the socket in the 107 bytes a Unix address holds (103 on macOS):
//!   `<folder of the store>/control.sock`, with links resolved. Move that folder to a shorter path, and change
//!   `store` in the configuration.
//!
//! The store is then still as that build left it, which can go on with it until the advice is followed.
//!
//! - **A link** has 16 random bytes behind its `#`. The service holds its SHA-256, in memory alone: a
//!   restart ends every link. Its 5 minutes are over when either the steady clock or the wall clock says
//!   so. One is open at a time, and it ends with the command that asked for it.
//! - **A credential** is 32 random bytes, of which the store holds the SHA-256. On the loopback it is good
//!   only with the key it was given for. A page gets it in the cookie `foldbots-<port>`, or by the outside
//!   name `__Host-foldbots-<port>` with `Secure`, which no script reads, and an app in the answer. The cookie
//!   counts only in a request with an `Origin`, `Authorization` only in one without.
//! - **A removal takes the device it names and no other.** What that one had let in stays, and passes to
//!   its author, or to none. Every device is told of each such one that its author left (`authorRemoved`), after a
//!   restart too. A store of before schema 7 did not keep that: its devices say nothing of it until the one
//!   they stand under leaves. The door forgets the credential first, and then its connections end, one that
//!   did not say `hello` yet too. A command of its that got no reply may have been done or not: what waited
//!   for it was dropped, replies too. If it is let in again it is the client it was, and sending the command
//!   again under the same id tells, by `alreadyApplied`.
//! - **A device not used for 90 days is forgotten**, the same way. One is used by a connection, a command, or a
//!   `/session`. The days are those the service ran, and an hour more, since the last use is
//!   written down once an hour.
//! - A device that left is told why for 30 days (`remember_gone`), the last 32 of them. Then it is a stranger.
//! - A device the list has, let in again, gets a new credential, the same id, its old author, and a new
//!   notice. The old credential opens nothing from then on, and the connections it opened end with
//!   `goingAway`: a tab of the same browser then comes back by itself, with the new cookie.
//! - A `/session` that brings a credential replaced while it waited, or in the 20 seconds before it came
//!   (`replaced_for`), gets 503 and sets no cookie: the browser has the new one by the time it asks again, and
//!   the old one does not come back over it. Only who the old one let in hears that: with its key, or by the
//!   outside name with a cookie given there. It is remembered in memory alone, and opens nothing. An answer
//!   that left before the link was used may still reach the browser after it, with the old cookie: the page
//!   takes turns for that (`apps/web`).
//! - A device that left and is let in again is the client it was, by its key. So its row stays in the store.
//!   One comes only with a link the owner made.
//! - Ten wrong codes in a minute, from all callers together, are looked up. The next hears
//!   `tooManyAttempts`, and a right one never does.
//! - After a crash each device and each removal is there whole or not at all. A device that was let in
//!   while its answer was lost to the crash is in the list, and needs another link.
//!
//! - `/pair` and `/session` take a place among the 16 of `entries` only once the door took the code or the
//!   credential, for as long as the store takes. Until its body came whole such a request has one of the 256
//!   places of a connection without a seat, for 5 seconds and 1 KiB at most, and the oldest makes way. So a
//!   program that sends halves without end does not shut the door: beside 800 of them, each opened again as
//!   soon as it was closed, 200 of 200 `/session` of a device were answered, the slowest in 1.3 seconds.
//!
//! No log, error or answer shows a code or a token, but for the line of `pair` that is the link, its QR
//! code, and the replies the contract gives them.
//!
//! # Known limits of the door
//!
//! - An authorised device can fill the 16 places of `entries`, and then no one is let in. The owner still
//!   removes it, by the WebSocket or by the terminal: neither passes through those places.
//! - `way` says by which name a device got its last credential. A program of this computer that calls the
//!   service by the outside name is written down as one of the network.
//! - A phone that leaves without a word, as when its line changes, keeps its place among its device's 8 until it is
//!   `silent`, a minute at most: Tailscale's proxy goes on holding the connection.
//! - **The bound of ten wrong codes does not bound the attempts**: the right code passes after any number of
//!   them. What keeps a guess out is that a code has 128 random bits.
//! - The 256 places of a connection without a seat are shared by halves of requests and by upgrades, and the
//!   oldest makes way. Beside hundreds of halves opened again without end, a `/session` sent 200 ms after its
//!   connection opened was cut in 3 to 20 of 50 tries, one sent after 50 ms in 2 at most, and one sent at once
//!   in none. Tailscale's proxy opens its connection once it has the head of a request, so by the outside name
//!   only the body can be late, and there a request that carries the credential of a device keeps its place,
//!   as its files do (`handshakes_kept`, 128 of the 256). Beside 800 halves opened again without end, 50 of 50
//!   `/session` of a phone were answered whose body came 200 ms after the head, and 50 of 50 whose body came a
//!   second after, against 45 of 50 without the cookie. **A phone that is not in yet can still be cut**, in its
//!   download or its `/pair`: the page asks again by the same link.
//! - Of those 128 one device keeps at most 16 (`handshakes_kept_per_device`): the page, its script, its style and
//!   its 13 fonts are all that a browser can ask of today's build at once. So it takes a stolen cookie of each
//!   of 8 devices to leave the owner's next phone without. A removed device keeps no place from then on: what it
//!   had on the way is not cut, and is the first to make way.
//! - **A page of another computer of the tailnet can keep a phone out until its browser forgets.** It may set
//!   cookies for the tailnet's whole domain, and a browser sends them here. They open nothing, but past 16 KiB of
//!   headers the phone's requests get 431. The cure is to clear the cookies of that domain on the phone.
//! - A request has 5 seconds to arrive by the outside name too (`request_within`). A body that comes 2 seconds late,
//!   as after one loss on the way, is in time. Past it the proxy answers 502, which the page takes for a
//!   service it could not reach: it asks again.
//! - The end of a file has 60 seconds (`close_within`) once the kernel has it. Behind the proxy that was less
//!   than 100 kB: with 2 seconds in place of the 60, a file of 1.5 MB came whole at 50 kB a second. So a line
//!   of 2 kB a second is enough for a file, as long as no pause is longer than 30 seconds (`takes_within`).
//! - Once this build opened a store, the build before refuses it: "schema version 6, newer than this
//!   build's 5". There is no way back but a copy made before. Moving up deletes every client that never was a
//!   device, or is remembered as one no more, with what was remembered of its commands. No message goes with
//!   them.
//! - A signal to stop that comes between two steps of the library that takes it, in the first instant of the
//!   program, may be lost. The program then goes on, and stops at the next one.
//!
//! # How it closes a connection
//!
//! It closes a connection with one of these reasons:
//!
//! | Code | Reason | When |
//! |---|---|---|
//! | 1007 | `undecodableFrame` | A frame the contract refuses, a binary one, one past the contract's bound, or bytes that break the WebSocket protocol. The replies to the commands before it go first |
//! | 1008 | `unsupportedVersion` | The client's version is older than the oldest served |
//! | 1008 | `helloTimeout` | No `hello` within 10 seconds of the upgrade. The replies due go first |
//! | 1013 | `tooManyConnections` | All 64 connections are taken, or this device's 8. Nothing it sent is read |
//! | 1008 | `deviceRemoved` | The device it belongs to was removed, or forgotten. What waited may not reach it |
//! | 1008 | `silent` | No byte moved to or from the client for 30 seconds, nor for 30 more after a WebSocket ping. A part of a frame counts |
//! | 1013 | `slowReader` | The client reads slower than the service writes, past a bound. What waited is dropped, and the frame may not reach it |
//! | 1001 | `goingAway` | The service is stopping, the updater went or came back, or the device was let in again and this connection has its old credential. At a stop the replies already made go first, for 2 seconds. For an old credential what waits is dropped, replies too. Either way a command without a reply may have been applied: its client finds `alreadyApplied` when it sends it again |
//!
//! For `tooManyConnections` the service finishes the upgrade first, because a browser tells its
//! page nothing of one that was refused. Only 16 connections are at it at once; past that the
//! answer is HTTP 503. The service reads at most 16 KiB more of what such a client sends, for at
//! most 2 seconds, and drops it: a client that sends more may lose the reason. A stop waits for
//! none of them.
//!
//! A client that calls the service by a name that is not its own, one that comes from a page of
//! another origin, one without the credential of a device, and one that does not offer the contract's
//! subprotocol are never upgraded: they get HTTP 403, 403, 401 and 400, which a page cannot tell from a
//! service that is down. So a page asks `/session` why. All four are judged before any place is taken, so
//! a stranger learns nothing of how many are connected, and takes no place from them.
//!
//! What is due goes first, and the close frame after it. A client that is told `undecodableFrame`,
//! `unsupportedVersion` or `helloTimeout` has the time to take all of it: as long as it goes on
//! taking bytes, with no pause of 30 seconds (`takes_within`), and 60 seconds in all
//! (`close_within`), from the moment the last reply is ready, however long the service took to make
//! it. So the largest page needs 26 kB a second here. The service sees no more of the last bytes
//! once the kernel has them, so for those only the 60 seconds count. A client that takes longer, or
//! pauses for longer, loses the rest and the reason, and sends again what got no reply.
//!
//! The other endings have 2 seconds (`close_hurried`): the client left, is `silent`, is a
//! `slowReader`, or was removed, and would only keep its seat. So has every connection when the service
//! stops, and those of a device when it is removed, one that was closing already included: a client on a
//! slow line can then lose a reply that was made.
//!
//! The service keeps the socket, and the seat, until the client took everything and ended its side, in
//! whichever order, or its time is up, and then has the kernel drop what the client did not take (a
//! reset). So the kernel holds no bytes on a socket the service has let go of. A client that read the
//! close frame and closed notices nothing. A client that never ends its side keeps its seat for those
//! 60 seconds. One that sends more than 4 MiB after the close (`read_after_close`) is reset at once,
//! and may lose the reason.
//!
//! A program with the credentials of eight devices can use that: it holds all 64 seats, breaks the contract
//! on each, and reads nothing. A seat then comes back after 30 seconds, or 60 when the kernel has all that
//! was due. With 64 that came back as soon as they could, for 100 seconds, an owner who tried ten times a
//! second was let in one to three times, and was out for 30 to 72 seconds at a stretch. Before these bounds
//! it was 19 to 35 times and 14 to 21 seconds, and cost the program about 2,200 connections where it now
//! costs 256: the seat that is kept longer serves the program too. The service does not hurry these closes
//! when the seats run out. The same program keeps every seat for good if it stays connected and answers the
//! pings, so hurrying would stop no such program, and would cost a client on a slow line its reply.
//!
//! A stop is the exception: the service resets no one. What the kernel has by then still goes to the
//! clients after the process left. For that, the service has it take as much as the buffer holds,
//! about 256 KiB for each connection, `goingAway` included. So a reply that was made before the stop
//! arrives when it and what was due before it fit in there, or when the client takes the rest within
//! the 2 seconds. That holds for a client that says nothing more. One that sends anything once the
//! process left, be it the answer to a ping, has its connection reset by the kernel, and loses what it
//! did not have yet: of a reply of about 106 KB, 6 KB arrived.
//!
//! What a client does not take then stays in the kernel, on a socket that no process owns, for as
//! long as the other side lives: no time ends it. 44 clients that did not read left 11 MB there, the
//! same 150 seconds later. All 64 can leave about 16 MB.
//!
//! # Limits
//!
//! [`Limits`] and [`Timing`] hold every one, with its default. For one connection: 50 frames a
//! second, and the service reads a faster client no faster; 16 commands in flight, any `hello`
//! after the first included, and one more is `busy`; 4 MiB waiting to be written before its
//! commands are `busy`, 8 MiB before it is closed, and 64 KiB of pongs. For all together: 64
//! connections, 8 of them for one device, 256 more before a seat, and 64 MiB waiting to be
//! written. For one bot: 200 reports a second and 16 queued, 4 messages being written, 8 requests
//! open. For the computer: 32 reads of folders it did not answer (`folder_reads`), of all clients, 8 of
//! them for one device (`folder_reads_per_device`), also once the connection that asked is gone; and 50 wishes
//! it is yet to take back, past which a new bot is `computerUnreachable` at once. For files: 2 asked of the engine
//! at once, 30 seconds for each try (`file`), 4 on their way to devices, and 1 GiB kept. With 10 MiB for each, that is 60
//! MiB of memory at most. Of the owner's own: 2 on their way in at once, some 4 MiB of memory; those of 2 messages on their
//! way to a bot, some 20 MiB with what they are sent as; and 32 that wait for their message.
//!
//! Before it has a seat, a connection has one of 256 places (`handshakes`): while it asks for nothing,
//! while its request arrives, and while a file or a refusal goes to it. One that asks for nothing is
//! closed after 15 seconds (`asks_within`). A request has 5 seconds to arrive, from its first byte on
//! (`request_within`), however steadily its bytes come. One that came whole then waits for its answer for as
//! long as the service needs, 60 seconds at most (`answered_within`). An upgrade leaves its place at once.
//!
//! When all 256 are taken, the connection that has been there longest is reset, and the next takes its
//! place, whatever the one was doing. A client that asks at once spends less than a millisecond there. So
//! a program that opens connections, says nothing, and opens each again when it is closed no longer keeps
//! the owner out. An owner who tried to connect about every 50 milliseconds beside it was let in each time
//! (a machine of 32 threads, its load between 16 and 26):
//!
//! | Silent connections | Let in | The wait, middle and longest | Before |
//! |---|---|---|---|
//! | 64 | 159 of 159 | 0.3 ms, 0.5 ms | 0 of 159 |
//! | 256 | 159 of 159 | 0.3 ms, 0.7 ms | 0 of 154 |
//! | 1,000 | 109 of 109 | 22 ms, 47 ms | 0 of 132 |
//!
//! With 1,000 the wait is in the kernel's queue, before the service sees the connection. The longest seen
//! in other runs was 239 ms.
//!
//! A known limit: a slow client that takes a file is pushed out too, and has to ask again. What counts is every
//! connection that has no seat yet, silent or not: with 255 silent ones and 8 downloads none came whole
//! either, and fewer than 256 clients that open and close without stop fill the places too on a loaded
//! machine (64 of them cut 2 of 10 downloads of 4 seconds). With 256
//! silent connections or more, none of 312 downloads of the app's script (351 kB) at 200 kB a second
//! came whole. As fast as the loopback goes, 1,161 of 1,162 did. A client that has its seat loses nothing.
//!
//! In memory a place holds at most 16 KiB of a request, and 32 KiB of the answer on its way: 12 MiB for all
//! 256. With 256 requests that were each a byte short of the 16 KiB, the process grew by 11 MB. The files of
//! the web app are there once, 16 MiB at most, whoever takes them. Of a larger build, a place that takes a file
//! holds up to 128 KiB of it beside: 32 MiB for all 256.
//!
//! What the kernel took is on its way, and no longer waits here. The service sets how much that may
//! be, because the kernel's own defaults let it grow to megabytes. The send buffer of a connection is
//! 256 KiB as Linux counts it (`kernel_bytes`, which it doubles): up to about 310 KB were seen in it
//! on a slow line. On Linux, no more than about 16 KiB of it are bytes not sent yet
//! (`unsent_bytes`), so little is there for a client that does not read. Neither rests on `tcp_wmem`
//! or `tcp_notsent_lowat`. A `net.core.wmem_max` under 128 KiB makes the buffer smaller, and
//! `tcp_rmem` says how much the kernel of a client on Linux takes in before the client reads any:
//! that is the client's.
//!
//! So what clients that do not read keep in the kernel has a bound: one buffer for each of the 64
//! connections, about 20 MB, one for each of the 256 before a seat that takes a file, about 80 MB, and a
//! few hundred bytes for each of the 16 being refused. None of it outlives its connection, except at a stop.
//!
//! These bounds do not add up to a ceiling on memory: the frame being written to a connection that
//! was cut does not count against the 64 MiB. It is in memory until the service gives up on it,
//! within 2 seconds, or within the 60 of its close when the connection was closing already. The
//! process was seen to take up to 240 MB while 50 clients kept asking for more of the largest pages
//! than they read. A frame that is still coming in is held too, up to 2 MiB for each connection, and
//! has no deadline of its own: a client that sends a byte of it at least once a minute keeps it there.
//!
//! **What tells a slow client from one that does not read is bytes that moved**, not frames that are
//! whole. A client took bytes when a write that had to wait for it went on. What the kernel takes at
//! once says nothing, since it does so for a client that is long gone.
//!
//! Past the 64 MiB, the service closes connections until what waits fits. It judges each alone, and
//! the first to go has the most of
//!
//! ```text
//! min(bytes that wait for it, the usual size)² × (time since it took a whole frame + 0.5 s)
//! ```
//!
//! The time runs from when the oldest byte came, if that was later. The usual size is the one that
//! half of all the waiting bytes are held within: with twenty connections of 3 MB and one of 5 MB, it
//! is 3 MB. Of two that weigh the same, the one with more bytes goes. One exception: a connection that
//! took no byte for 30 seconds (`takes_within`) goes before one that did, when it counts for as many
//! bytes. What a closed connection still held in the service is freed as said above.
//!
//! - A client that asks for one page and is busy before it reads is not closed for those that ask for
//!   two: it goes only once it waited about four times as long as each of them, the half seconds
//!   included. Beside connections that were all just made, that is 1.5 seconds. This holds while the
//!   usual size is two pages or more. Where most of what waits is in connections of one page, the
//!   usual size is one page, those of two count as one, and the one that waited longer goes: the one
//!   page after 1 second before the two after 0.9.
//! - One that asks for more than the others is judged by its time alone, and not for how much more it
//!   is.
//! - The tabs of one browser are one device, and which device a connection is of plays no part. So eight tabs
//!   are eight connections with a page each, and none goes for what the others hold.
//!
//! A known limit: one of them has to go, and the service cannot tell a client on a slow line from a
//! program that reads slowly on purpose. With as much waiting as the others, the one that has been at
//! its frame for the longest goes, though it takes bytes and they take none, until they took none for
//! 30 seconds. So one that reads the largest page at 60 kB a second, which takes it 26 seconds, is
//! closed as soon as others that hold as much go past the 64 MiB. One that asks for several pages at
//! once goes too, when it is busy for longer than the others last. A client that is 8 MiB behind is
//! closed however steadily it reads.
//!
//! Two cases were measured worse for an honest client than before these bounds, on a loaded machine:
//!
//! - A program can shape what waits so that the cap at the usual size shelters its own large and
//!   recent connections, and the owner's are what is left. With 36 connections of one page that came
//!   back every 1.2 seconds and 8 of three pages that read one every 0.3, an owner who paused a
//!   second before reading lost 65 in 100 of the tabs, where it was 52. Without the cap those tabs
//!   are spared, and a single tab with three pages waiting goes 79 times in 100.
//! - A client that is cut is now reset, learns of it sooner, and comes back about 1.8 times as often.
//!   That is more asked of the service, and so more cuts: of four tabs that each asked for four pages
//!   beside 50 slow readers, 28 in 100 were cut where it was 7, and of one such tab 11 where it was 5.
//!   With clients that come back no more than once in 30 seconds there is no difference.
//!
//! **The lowest rate this tolerates** follows from the client's own kernel. Once its buffer is full,
//! it takes no byte more until the client emptied most of it, and nothing on the service's side can
//! tell such a client from one that stopped: no byte is acknowledged meanwhile. With the 128 KiB Linux
//! gives by default, that is one step of about 128 KB: every 16 seconds at 8 kB a second, 32 at 4, and
//! 63 at 2. So the 30 seconds need about 4.5 kB a second, and the 60 without a byte after which a
//! client is `silent` about 2.2. A client with a smaller buffer is seen in smaller steps, and may be
//! slower. One with a larger needs more.
//!
//! The store holds 4 GiB ([`Limits::stored_bytes`], `storedBytes` in the configuration), counted by SQLite's
//! own count of pages in use, so counting costs nothing. At that bound a report that adds text, a new
//! request, and a message of the owner's are refused; the message being written ends as failed, with what it
//! had. One report may go past the bound, by about twice its size: the store keeps its text in the message
//! and again in the event. The event is JSON, so text of control characters alone takes seven times its size,
//! and the largest report about 2 MB. Clients read, answer requests and mark what they read as before; those
//! few bytes are not held to it.
//!
//! Every client is told that the space is full, in the state and by `spaceFullChanged`, in the same
//! commit that filled it; a message of a bot's that could not go on ends as `spaceFull`, and one of
//! the owner's is refused with the same word. The engine hears
//! [`Refused::Full`](engine::Refused::Full), and the standard error says it once per run.
//!
//! The space has room again once 1/64 of the bound is free, 64 MiB of the 4 GiB. Pages leave the
//! store by themselves, as a delivery reaches its engine, a request ends, and the event log lets its
//! oldest go. Without that margin a space at its bound would fill and make room by turns, at each
//! message. The service looks after each report, each message, and every 10 seconds, so clients hear
//! of the room without a message to find it. It deletes nothing to make room, and no client can ask
//! it to. The way out of a space that stays full is a larger `storedBytes` in the configuration and
//! a restart, and takes no message. The log beside the file is not counted; it holds a few megabytes
//! between two checkpoints.
//!
//! A device holds 8 connections at most, so eight of them can hold all 64 and keep another out; those
//! connected are still served. Whoever is no device holds none. When a device was last seen is written
//! down once an hour: a `ping` and a read write nothing else, so they cost the disk nothing.
//!
//! A client that vanished without a word gives its seat back 62 seconds after the last byte moved:
//! 30 until the ping, 30 more, and 2 for the close. What is written to it meanwhile changes nothing.
//! The ping waits behind what is due, and need not arrive for a client to count as there: bytes that
//! move are enough, either way. So a client that sends nothing of its own may take minutes over a
//! large reply.
//!
//! A known limit: once the kernel holds the last of a reply, the service sees nothing move until the
//! client answers the ping behind it. So a client must take what the kernels hold within those 60
//! seconds: at most 310 KB here and what its own buffer has, or about 7 kB a second. One of version 3
//! is no better off, since it sends one ping and waits.
//!
//! A page hears of a frame only when it is whole, so the web client cannot see bytes move. It waits
//! up to 250 seconds for one (`GIVE_UP_AFTER_MAX_MS` of the contract), after shorter waits on the
//! connections before: the largest frame needs 9 kB a second there. Until it gives up it looks
//! connected. A slower line never brings it.
//! Only a reply cut in parts would end that, and it takes a change of the contract.
//!
//! It runs on Linux. The code asks for a Unix system, so it does not build on Windows, and never did.
//! On another Unix `unsent_bytes` is not set: the buffer still bounds what the kernel holds. There,
//! too, a client that ended its side before it read all may lose the end of it: the service waits for its
//! kernel to send the last byte, and knows of that because the socket then has no peer
//! (`peer_addr` fails), which was seen on Linux alone. Where it fails earlier the reset comes too
//! soon, and where it never does the seat is kept for the 60 seconds. This was neither built nor tried
//! there, and the tests that read the kernel's own lists are for Linux alone.
//!
//! # What it does not do yet
//!
//! - It has no adapter to a real engine: [`engine`] is the port it uses, and [`run`] is where the program that
//!   has one starts.
//! - It does not edit or remove a bot of the file while it runs: that takes the file and a restart.
//! - It does not move a bot to another folder.
//! - A bot does not write to another: what one says waits until the owner writes to the other.
//! - It does not split a channel into segments or switch between them, and it has no library and no
//!   notes.
//! - No program turns its [routines](#routines) on yet, and it has no push notifications.
//! - It reads the usage limit only off the tasks of the bot itself, and not off its login.
//! - It is reached from another device through Tailscale alone, by one address, and only a service with `web`
//!   has the page a link opens.

mod admit;
mod ask;
mod bots;
mod called;
mod changing;
mod channels;
mod clock;
mod commands;
pub mod computer;
mod config;
mod control;
mod core;
mod courier;
mod devices;
pub mod engine;
mod entry;
mod errands;
mod files;
mod http;
pub mod lab;
mod limits;
mod links;
mod making;
mod names;
pub mod node;
mod notices;
mod origin;
mod outbox;
mod own;
mod pace;
pub mod picture;
mod places;
mod private;
mod program;
mod queue;
mod removed;
mod reports;
mod roll;
mod routines;
mod running;
mod server;
mod space;
mod spaces;
mod store;
mod tasks;
mod times;
mod update_files;
pub mod updater;
mod updates;
mod uploads;
mod web;

pub use crate::core::Step;
pub use bots::{BadBots, Bots, DeclaredBot};
pub use clock::Clock;
pub use commands::{
    FILES_VERSION, OLDEST_VERSION, ROUTINES_VERSION, SERVED_VERSION, TASKS_VERSION,
    UPDATES_VERSION, UPLOADS_VERSION,
};
pub use config::{Config, ConfigError, EngineSection, UpdateSection};
pub use courier::Reports;
pub use limits::{Limits, Timing};
pub use origin::{Address, NotAnAddress, NotAnOrigin, Origin};
pub use private::NotPrivate;
pub use program::{Prepared, Setup, run};
pub use server::{Central, Options, ServeError, serve};
pub use space::{Seed, SeedChannel};
pub use store::{Store, StoreError};
pub use update_files::UpdateFiles;
pub use uploads::Pictures;
pub use web::{Web, WebError};
