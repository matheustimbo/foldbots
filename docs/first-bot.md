# The first bot on your own computer

This page takes you from nothing to a conversation with one bot, and back to nothing. You can do all of it from a phone, over SSH. Every command runs on the computer, in the folder of this repository, unless the page says "on the other device".

Plan for 20 minutes. The first `setup` is the longest wait: it downloads the tools, Flutter among them, and builds the programs and the page. That took four minutes on a fast computer with 32 processor threads, and takes longer on a slower one or a slow connection. Nothing is printed meanwhile.

## What this test is

- One bot, on your own Claude Code login, working in a folder made for the test. No API key. You can [make more in the app](#make-another-bot-in-the-app).
- A separate T3 Code, 0.1.17, on port 4773 and with a home of its own. Your own T3 Code is not used or changed.
- A page on port 5180 that only this computer can open. Another device reaches it through SSH, or [through Tailscale](#from-your-other-devices-through-tailscale).

## What to know before you start

- **The bot acts without asking.** It writes files and runs commands in its folder. It can break everything there. The folder is a copy, so your original is safe. You can have it [ask you first](#have-the-bot-ask-you-first).
- **The bot holds your Claude login's token, and that is the whole login, not model calls alone.** Claude Code signs in with several rights. One of them, `user:mcp_servers`, is how it lists what you connected to your Claude account. So whoever gets the token can spend your plan, and may reach what is connected, such as your mail, files or chat, until the token expires. What Anthropic's server really accepts with it was not proven. Take the worse case.
- **Nothing stops a bot that wants to give the token away.** Put nothing private in its folder, and do not send it to read pages or files from people you do not trust. If you think the token got out, go to [section 9](#9-if-you-think-the-token-got-out).
- **A device you let in can put a bot in almost any folder of your home.** See [what the app shows, and what a stolen phone means](#what-the-app-shows-and-what-a-stolen-phone-means).
- **What the bot asks comes to you as a card**, and the bot waits for your answer. What cannot be shown to you whole is refused by itself: you see no card, and the bot is told why.
- **The program that your devices talk to, `foldbots-server`, has no wall.** It runs as you, beside your T3 Code. It checks each request. But were there a mistake in it that let someone run a program of theirs in its place, that program could do on this computer what you can, also read the key with which FoldBots speaks to T3 Code. So let in only devices of your own.
- **It uses your plan.** What the bot does counts in your Claude usage.
- If you look into the bot's folder, use `ls` and `cat`. Do not run your own `git` there: the bot can write files that a customised git would run.

All of this is about bots with a wall around them, which is what you get unless you ask for something else. [With no wall](#with-no-wall) much of it is different, and worse.

To see the names of your login's rights, and nothing else of it:

```sh
jq -r '.claudeAiOauth.scopes[]?' ~/.claude/.credentials.json
```

## 1. Check your login by itself

This asks Claude one thing with your login's token alone, the way the bot will. If it fails here, the bot will fail too, and you know why.

```sh
(
  set +x                              # a shell that traces would print the token
  set -eu
  unset ANTHROPIC_API_KEY ANTHROPIC_AUTH_TOKEN ANTHROPIC_BASE_URL
  login=~/.claude/.credentials.json   # the account to test
  claude=$(command -v claude)         # must be Claude Code itself
  token=$(jq -er .claudeAiOauth.accessToken "$login")
  folder=$(mktemp -d)
  trap 'rm -rf -- "$folder"' EXIT
  cd "$folder"
  CLAUDE_CODE_OAUTH_TOKEN=$token CLAUDE_CONFIG_DIR=$folder \
    prlimit --core=1:1 "$claude" -p 'Reply with the word ok.'
)
```

It needs `jq`. Copy it whole, with the brackets.

If your `claude` is a shortcut that switches between accounts, put the program's own path after `claude=`. On Arch Linux that is `/usr/lib/claude-code/claude`. Put the file of the account you want after `login=`.

| What you see | What it means |
|---|---|
| `ok` | Good. Go on. |
| `401`, or words about a token that is not valid or expired | The login is old. Open Claude Code as you always do, send it one message, and try again. |
| `Could not open file`, or nothing at all | There is no login in that file. Sign in with Claude Code, or name the right file. |
| Words about a limit | The login works, and your plan's usage is spent for now. |

## 2. Set up

```sh
scripts/first-bot.sh setup
```

It first checks the computer. If something is missing it says what, and the command that installs it. Then it asks three things, and Enter takes the answer in brackets:

1. **The project.** Enter gives the bot a small sample. If you name a folder, the bot gets a copy, and can read all of the copy. See below what goes into it.
2. **The bot's name.** Enter for `Lia`.
3. **The model.** Enter for `claude-opus-5-6`. The other choice is `claude-sonnet-5-6`.

What goes into the copy of a folder you name:

- **A git repository, or a folder inside one:** the files of the last commit there, and nothing else. What is not committed stays out, such as a `.env` that git ignores. The history stays out too: deleted files, older versions, other branches and stashes. A password that is in the last commit does go in, so look before you name the folder. A submodule goes as an empty folder, and a file kept with Git LFS goes as its short pointer text, not the file.
- **A folder that is in no git repository, and has none in it:** all of it, hidden files and a `.env` too. `setup` says so when it did it.
- **Refused:** a folder with a repository somewhere inside it (name that repository instead), a bare repository or a `.git`, and a repository whose last commit has no file there. Also your home folder, Claude Code's own folder, `~/.ssh`, `~/.gnupg`, `~/.config`, `~/.t3` and all that is in them, any folder with a Claude Code login in it or above it, and the test folder. `setup` says which of these it was.

At the end you see `Ready.`, where the bot's folder is, and `Next: scripts/first-bot.sh start`.

It also says whether the app can make more bots, and names the folders of your home that the app does not show because others on this computer can change them. To learn where your programs are, `setup` and `update` run your shells once, with their startup files and no network.

Read the line `The bot will use the Claude login in ...`. If it names the wrong account's folder, run it again with the right one:

```sh
scripts/first-bot.sh setup --login /path/to/the/folder
```

Everything is in `~/foldbots-test`. Running `setup` again is safe: it keeps your answers and the bot's work, also when the folder you named is gone by then. After an `update` (part 10), run `git pull` in this folder first. `setup` takes the programs from here, and refuses when what is here does not come after what your test has, or when it cannot tell: older programs may not read the newer conversations.

### With no wall

The wall is what keeps a bot in its folder and off the network. On some computers it cannot start, as on an Ubuntu whose AppArmor lets bubblewrap, the program that makes the wall, mount nothing. `setup` tries that, and then says so and stops. It never leaves the wall out by itself. You can tell it to:

```sh
scripts/first-bot.sh setup --no-wall
```

It says once what that means, and asks. Type `yes`. `--no-wall --yes` is a yes too, and so is `FOLDBOTS_TEST_NO_WALL=1` in the place of the flag.

**With no wall, any bot, and any device that you let in, can do on this computer what your user can.** A bot is then what Claude Code is in your own terminal, but it does not ask you first:

- It can read, change and delete every file of yours, not only those in its folder. It can use your keys, the programs you are signed in to, and the network.
- **Where `sudo` asks you no password, a bot is root too**, and so can do anything to the whole computer. `sudo -n true` tells: if it prints nothing, it asks for none.
- So can whoever holds a device that is in, unlocked, by writing to a bot. What [the app shows](#what-the-app-shows-and-what-a-stolen-phone-means) of your folders, and the list `never`, say where a bot begins, and hold nobody back.
- Whatever a bot reads can tell it what to do: a page, a file, a mail. Nothing but the bot's own judgement stands between that and your files.
- It can also reach FoldBots' own files, with the keys to its T3 Code. So one bot can speak in the place of another, or let a device in.
- [Having it ask you first](#have-the-bot-ask-you-first) helps against a mistake, and is no wall. **What your own Claude Code settings already allow runs with no card**, though the app says that every command waits for your yes: with a rule such as `Bash(*)` in `~/.claude/settings.json`, that is every command. A bot can also write such a rule for itself, in the `.claude` of its folder.

What else is different:

- **Your login.** Claude Code uses it where it is, and renews it by itself, as in your terminal. Nothing copies it. The rows of [section 6](#6-when-something-does-not-answer) about a login that expired or was renewed are for bots with a wall.
- **Your Claude Code's settings.** The bots have your settings, your permission rules, your hooks, your memory and your MCP servers. T3 Code's own tools stay closed to them, since what opens those opens all of that T3 Code. FoldBots adds one server, `foldbots`, with which a bot tells you the steps of its work, and writes nothing in your files for it. If you have one of the same name, the bots do not get yours. Outside of FoldBots it works as before.
- **A Claude Code whose administrator set its MCP servers**, in `/etc/claude-code/managed-mcp.json`. It takes no other server, so the bots work there and cannot tell you their steps. The same is true where Claude Code's settings deny the server `foldbots` or allow only others, by `deniedMcpServers` or `allowedMcpServers`, or where you turned `foldbots` off.
- **Your environment.** The bots get `PATH`, the language, and where your keys' agent is, as they were in the terminal where you typed `setup`. Type `setup` again after you change your `PATH`. They get no other variable of that terminal, so a key that you keep in one is not there. `setup` refuses one of these that is longer than 4096 bytes, or that is no plain text.
- **What a bot starts ends with its session**, a server in the background too. Not so what it started with `sudo`, whoever that runs as, you included, or what it asked systemd, `cron` or Docker to start. That goes on, also after `stop`, which cannot see it and says so. To look for it, list what started last on the computer, with the newest at the end, and compare the times with when the bot worked: `ps --ppid 2 -p 2 -N -o pid,user,lstart,args --sort=start_time | tail -n 30`.
- **`clean`** does not undo what the bots did in other places. What Claude Code wrote down of the conversations stays in its own folder, `~/.claude/projects`.

It holds for the whole test, and so for the bots that you make in the app. `update`, `back`, `autostart` and another `setup` keep it, and `status` says it in one line. Nothing in the app can turn it on. A test that has walls keeps them: to have one with none, run `clean` first, which deletes the conversations, or name another folder in `FOLDBOTS_TEST`. The way back to walls is the same: `clean`, and then `setup`.

## 3. Start

```sh
scripts/first-bot.sh start
```

After some seconds the last line is `ready: http://127.0.0.1:5180/pair#...`. That link lets in **one** device, **once**, in the next 5 minutes. Treat it like a password.

It keeps running when you close the terminal or the SSH connection. It does not come back by itself after the computer restarts, unless you [ask for that](#start-by-itself-with-the-computer).

If the connection drops before you see the link, connect again and run `start` again. One of two things happened:

- **The computer noticed the drop while `start` was at work.** Then `start` stopped what it had started, and this new `start` begins from nothing.
- **The computer did not notice in time.** A phone that loses its network says nothing, and the computer can take minutes to find out. Then `start` went on to its end, everything runs, and you did not see the link. The new `start` says `The test is running already`. Run `scripts/first-bot.sh link` for a new link, or `stop` to end it all.

If it says that only a part of the test runs, or if the first `start` may still be at work, run `stop`, and then `start`.

## 4. Open the page

**On the computer itself**, open the link in a browser.

**On another device**, first run this there, with your user name and the computer's name, and leave it open:

```sh
ssh -L 5180:127.0.0.1:5180 OWNER@COMPUTER
```

On a phone, an SSH app does the same under "port forwarding": local port 5180, to `127.0.0.1` port 5180. Then open the link in that device's browser.

The page is in Portuguese. It asks `Que nome este aparelho vai ter?`, which is the name you will know this device by. It proposes one, such as `Chrome no Linux`. Keep it or write another, and press `Entrar`.

You see your space with the bot in it, and for a moment `Pronto. Este aparelho entrou como ...`. Open the bot, which is in the list under `Conversas`, as `Code Lia`. Under its name you see `Livre`: it is free.

If the link was used or is too old, the page says so after you press `Entrar`. Make another:

```sh
scripts/first-bot.sh link
```

The page then also names two other ways to a new link: `Adicionar aparelho`, on a device that is in, and the command `~/.foldbots/foldbots-central pair`. That command is for a FoldBots that was installed, and never finds this test. Here, use the line above instead.

**If you let a second device in**, the first one shows a strip with its name, such as `Chrome no Android entrou`, and two buttons:

- `Fui eu`: it was you. The strip goes away.
- `Não fui eu`: it was not you. The page opens that device in the list. Press `Remover`, and then the same button again when it says `Confirmar: remover`. Its access ends at once.

A press in the first second after the strip appears does nothing. To see the devices that are in at any time, choose `Ajustes` in the bar, and then `Aparelhos`.

## 5. Six things to type

While it works, the word under the bot's name changes: `Pensando`, `Trabalhando`, `Escrevendo`, and `Terminou` at the end. The first answer takes longest, because the bot's session starts then. A long answer appears one paragraph at a time.

**One. A question about its folder.**

> What is in this folder?

The bot answers with what is in it. In the sample project, that is a price list and a script that adds up an order.

**Two. A file and a command.**

> Make a file called hello.txt that says hello, and count its bytes with a command.

The bot says it did, with no question to you. Look for yourself:

```sh
cat ~/foldbots-test/bots/lia/project/hello.txt
```

You see what the bot wrote.

**Three. A question for you.**

> Ask me which colour I like, with your question tool.

The word under the bot's name changes to `Espera sua resposta`, and a card comes: `Pedido de Code Lia`, the bot's question, and `Abrir`. Press `Abrir`. The card now shows what you can pick, one button each. Press a colour: that sends it. A press in the first second after the card appears or opens does nothing.

The card goes away. In its place stays `Respondido`, with the question, and your answer under it. The bot goes on, and its next message shows that it heard you.

The card has two more buttons:

- `Responder com suas palavras`: what you write in the field below then goes to the bot as the answer.
- `Cancelar a tarefa`: the bot stops what it was doing. It asks you to press it twice.

**Four. A second message while it works.** Send the first, and send the second before the answer ends:

> Write ten paragraphs about the history of bread.

> This is my second message. Say that you got it.

The bot finishes the first answer, and then answers the second.

**Five. A restart in the middle of an answer.** Ask for something long:

> Tell me a long story about a baker.

When the first paragraphs are on the page, run on the computer:

```sh
scripts/first-bot.sh restart-server
```

The page loses its connection and comes back by itself. The half story stays, with `Parou antes de terminar esta mensagem. O serviço parou e começou de novo.` under it. After it the whole story appears, because the bot never stopped writing.

**Six. Work of several steps.** Ask for it:

> Make a page about bread in three steps: a title, a text and a list.

When a bot splits its work into steps, the work is a task. A strip comes over the field, with the step the bot is at and `Passo 2 de 3`. Press the strip and it opens on all the steps. `Ver a tarefa` there shows the task on a page of its own, with what you asked for.

At the end the strip goes away, and `Tarefa concluída` stays in the conversation. Press that line for its page. All tasks, of all bots, are in `Tarefas`, and those that wait for you come first.

You do not have to watch it. If the bot is cut in the middle, by `restart-server`, by an update or by an error, it goes on with the task from where it was. The page of the task says what it waits for:

| What it says | What you do |
|---|---|
| `Vai tentar de novo` or `Espera a vez` | Nothing. It goes on by itself. An error is tried again after one minute, and then after five. |
| `O limite do Claude acabou` | Nothing. It goes on by itself once your plan lets it. |
| `Falta 1 passo`, or more | The bot stopped before the end, and may have asked you something. Answer it in the conversation. |
| The name of the bot, and `está em pausa` | Resume the bot, with the button that is there. |
| `Não deu certo` | It tried three times. The conversation may say why. Ask again. |

To end a task, open it and press `Cancelar a tarefa`, and then the same button again. Try it with something long:

> Write a whole book about bread, chapter by chapter.

The bot stops at once. What it did in its folder stays there.

A question, or work of one step, is no task. The bot decides which it is. If you want to follow some work and no strip comes, ask the bot for the steps.

**One more, if you have time.** Wait three minutes and ask `Are you still there? What did I ask you first?`. The bot's session ends after two minutes with nothing to do, and a new one takes up the conversation. The bot should still know your first question. The new session does not continue the old one: T3 Code tells it the conversation again, so the first message after a pause uses more of your plan when the conversation is long.

### Start by itself with the computer

This is off until you turn it on:

```sh
scripts/first-bot.sh autostart
```

It writes one unit of your own systemd, `~/.config/systemd/user/foldbots-first-bot.service`, and nothing as root. Nothing starts at that moment. `status` says in one line whether it is on. To undo it:

```sh
scripts/first-bot.sh autostart off
```

What runs goes on. `clean` takes the unit away too.

**By itself, the unit starts FoldBots when you log in, not when the computer starts**, and when you log out of your last session, an SSH one too, systemd stops what the unit started. For it to start with the computer and stay, run this yourself. The script never does:

```sh
loginctl enable-linger
```

From then on your user's systemd starts when the computer does, and runs all the services of your user with nobody logged in, not only this one. `loginctl disable-linger` undoes it. `status` says which of the two you have.

- It starts the version that runs, after an update and after a `back` too.
- It prints no link. A device that is in connects by itself, and for another one run `scripts/first-bot.sh link`.
- After `stop`, it stays stopped until the computer starts again, or you type `start`.
- After T3 Code found a Claude Code or a Codex outside the bot's walls, the computer does not start it. Read what `status` says, and then type `start` yourself.
- If it does not start, it does not try again. `status` says so, and why, which is also in `logs/boot.log` in the test's folder.
- A computer without systemd hears that it cannot, and nothing changes.
- If the test folder is on a disk that is mounted only later, nothing starts, and `status` says so.
- A `back` to a version from before `autostart` turns it off, and says so.
- If `autostart` says that the version that runs is from before it, run `update` first.

### From your other devices, through Tailscale

With this, a phone opens the page with no SSH line, wherever it is. Read [steps 5 to 7 of the installation](install.md#5-look-at-the-computers-name-and-change-it-now-if-it-is-private) first: they say what it costs, how to see what this computer shows already, and what never to do. In short, the computer's name becomes public, and every device on your Tailscale network can open the page, though none gets further without a link of yours.

1. Point Tailscale at the page of this test. `8443` is the door that the other devices use, so take one that `tailscale serve status` does not show, and `5180` is the page's port:

   ```sh
   sudo tailscale serve --bg --https=8443 5180
   ```

2. Tell the test the address that this printed, with the port and without the `/` at the end:

   ```sh
   scripts/first-bot.sh address https://machine.example-tailnet.ts.net:8443
   ```

If it answers only with the list of commands, run `git pull` in this folder first. If it says that the version that runs is from before `address`, run `update`.

This restarts the page's service and nothing else, so a bot that is at work goes on. From then on `start`, `link` and `back` print two links: one for another device, with Tailscale on there, and in the last line the one for this computer. They are one link at two addresses, so the first device that uses either of them uses up both.

The address stays through `update`, the button in the app, `back` and `setup`. An address that you wrote in `central.json` yourself stays too. `scripts/first-bot.sh address` shows it.

**After a `back` to a version from before `address`,** `start`, `link` and `back` print only this computer's link, and the script refuses `address` and `address none`. The address itself still works for a device that is in. The next `update` brings all of it back.

To end it, type both. The script never runs `tailscale`, so the first one is yours:

```sh
sudo tailscale serve --https=8443 off
scripts/first-bot.sh address none
```

### Have the bot ask you first

Open `~/foldbots-test/v/1/central.json` and add this line right below `"engine": {`. The `1` is the number of the version that runs: `scripts/first-bot.sh status` says it in its first line. When that line says that your test is from before there were versions, the file is `~/foldbots-test/central.json`.

```json
    "asksFirst": ["lia"],
```

Then run `scripts/first-bot.sh restart-server`. What the bot was doing without asking is stopped. From then on each command that Claude Code does not run by itself comes to you as a card, and nothing of it happens before you answer. To see one, type:

> Make a file called allowed.txt with a command.

The card says `Posso rodar este comando?`. Press `Abrir`, and under `Comando que vai rodar` is the whole command. `Aprovar` lets it run, once. When it is too long for the screen, `Aprovar` works only after you saw all of it. `Negar` does not let it run, and the bot goes on without it. `Negar com um recado` does the same, and lets you write to the bot why. `Cancelar a tarefa` stops the bot. None of these three is done at the first press: you confirm it with a second one.

- The bot cannot use its tools for editing files then: T3 Code does not say what would change, so you could not read it. The bot is told to use a command.
- The command on the card is whole. What T3 Code does not say is what the bot set beside it, such as a time limit, or that it goes on in the background.
- In a test [with no wall](#with-no-wall), what your own Claude Code settings already allow comes with no card.
- It is a courtesy of Claude Code, and no wall. What Claude Code takes for harmless, such as reading a file, it does without a card.
- To undo it, take the line out and run `restart-server` again. `setup` and `update` write the file anew, without the line. So after an `update` the bot acts without asking again, until you put the line in the new version's file.

### Make another bot in the app

On the phone, or on any device that is in:

1. At the start page (`Voltar ao início`, from a conversation), press the plus button, and then `Novo bot`.
2. Write a name in `Nome` and what it does in `Função`, in one or two words, such as `Nuno` and `Textos`.
3. `Pasta` shows a new folder, `FoldBots › textos`. Leave it so for a first try. Press it to choose one of yours.
4. Press `Criar bot`. It takes some seconds. Its conversation opens, and says `Nuno trabalha em` with the folder.
5. Type to it:

> Make a file called hello.txt that says hello, and count its bytes with a command.

Then look on the computer:

```sh
cat ~/FoldBots/textos/hello.txt
```

- Nothing is started again, and the other bot goes on meanwhile.
- A bot made in the app has your Claude login's token too, and all that [the start of this page](#what-to-know-before-you-start) says of a bot is true of it. Under `Como trabalha` you choose its model, and whether it acts directly or asks first. That choice stays after an `update`.
- **In a folder of yours it works on the files themselves, not on a copy.** What it changes or deletes does not come back by itself. Have a copy.
- `stop` stops all the bots. `clean` deletes them and their conversations, and leaves `~/FoldBots` and your own folders as they are.

If the plus button offers no bot, `scripts/first-bot.sh status` says why, below the version.

### Change, pause or remove it

Open the conversation of the bot you made and press the pencil at its top, `Editar Nuno`.

- **Its name, what it does, its face and `Como trabalha`**: change them and press `Salvar`. What has a lock waits until the bot is done or paused.
- **Its folder**: the bot starts over in the one you choose. It remembers nothing that was said before, in its conversation or in a channel. You can still read all of it, and the old folder stays with every file in it. What the bot committed and did not take to the folder is no longer there for it. `foldbots-node` keeps it for 30 days in `old`, beside its own files.
- **`Pausar`** stops it at once, in the middle of a task too. What it already did stays in the folder, and what you write meanwhile waits. **`Retomar`** brings it back, and it answers what waited. If you wrote its folder in the list below meanwhile, and typed `stop` and `start`, it does not come back.
- **`Remover`** takes it out of the app for good, with its memory. It asks you to confirm with a second press. The conversation stays, to be read only. **The folder stays with every file in it**, and from then on it is a folder like any other of yours: another bot can be put in it. To keep bots out of it, write it in the list below.
- The first bot, which `setup` made, has no pencil. It can be paused, from the menu of its line in the list of conversations, and not changed or removed here.

### What the app shows, and what a stolen phone means

The app shows the folders of your home by name, and never a file by itself. A bot can show you a picture (JPEG, PNG, GIF or WebP, up to 10 MB) in its message: a bot with a wall only from its folder, and one with none from wherever your user can read. FoldBots keeps a copy, which goes with the conversation. You can send pictures too, up to 8 in a message, with the button beside the field. The app makes each smaller and takes the place where a photo was taken out of it first. The bot's model reads them, so they go to whoever runs it, as your words do. The app does not show, and gives to no bot:

- hidden folders, such as `.ssh` and `.config`, and what your hidden files are links to;
- the folders where your shells look for programs, `bin`, `go` and `snap`, the folder of this test, and the folder of this repository where you type its commands;
- the folder of your Claude login, and a folder that looks like a copy of a home;
- links, other disks, and folders that others on this computer can change.

A folder at the top of your home can be opened and not chosen. The list of the folders with programs is in `~/foldbots-test/never`. Write one more path there, one in a line, to keep bots out of that folder too: `~/Private`, or the whole path. Then type `stop` and `start`: from there on it counts, and a bot that works in such a folder already does not start again. `back` and an update keep the list. `scripts/first-bot.sh status` says which lines name no folder that is there, and which shell did not say where it looks for programs. `start` adds the folders that your terminal looks in, and names them.

To know what your hidden files are links to, the node service searches your hidden folders. It does not search `~/.t3/artifacts` and `~/.t3/worktrees`, where agents may keep millions of files: a link into one of them closes it, and what a link inside them leads to is not known. `setup` and `update` write this in `node.json`, as `not_searched`.

This finds the folders of programs, and not a file that your shell reads from another folder, such as with `source ~/dotfiles/aliases`. Write such a folder in the list yourself.

So **whoever holds a device of yours, unlocked, can put a bot in any other folder of your home, one after another**. Such a bot can:

- read every file there and show it in the conversation, with what was once committed in its git repository;
- change and delete those files;
- leave a file that runs as you later, when you use `git`, an editor or a build in that folder;
- show your Claude login's token.

It cannot see the rest of your computer, and it cannot reach the network by itself. When a bot is put in a folder that was there already, your other devices show a notice, with the bot and the device that did it.

If a phone is lost:

1. On another device, open `Ajustes`, `Aparelhos`, and remove it. With no other device, run `scripts/first-bot.sh stop` on the computer. The lost phone is still let in at the next `start`, so when you start again, open the link on another device at once and remove the phone there.
2. Removing the phone does not stop what its bots already began. `scripts/first-bot.sh stop` does.
3. Look at the folders the notices name before you run or open anything in them. FoldBots cannot bring a file back.
4. Do what [section 9](#9-if-you-think-the-token-got-out) says about the token.

Do not put a bot in another copy of this repository whose scripts you run: only the one where you typed a command is on the list.

## 6. When something does not answer

```sh
scripts/first-bot.sh status
```

It says which of the three parts run, and the updater beside them, and shows the last lines of each log. T3 Code prints some lines that could hold a secret. They are cut, and `status` says how many.

| What you see | Likely cause, and what to do |
|---|---|
| The browser finds nothing at the address | On another device, the SSH line is closed: run it again. With Tailscale, see that it is on, on both. On the computer, look at `status`. |
| `Este link não vale mais.` | Make another with `link`. |
| `Outro aparelho já entrou com este link.` | Make another with `link`. If it was not you who used it, look in `Ajustes`, `Aparelhos` on a device that is in, and remove the one you do not know. |
| `Este aparelho já estava dentro.` | This browser did not need the link. Press `Abrir o FoldBots`. |
| A part is `not running`, or `start` or `link` says that only a part of the test runs | Run `stop`, and then `start`. If it ends again, its log says why. |
| The bot's answer speaks of `401` or of signing in | The login expired. Open your own Claude Code, send it one message, and write to the bot again. |
| The bot stops and the page says only that it failed, or a code such as `125` | The reason is in the node service's log, which `status` shows. Most often the login is missing or can be read by others. |
| A session of the bot ends while you use your own Claude Code | Your Claude Code renewed the login. Write to the bot again. |
| T3 Code's log says `Claude Agent CLI health check failed` or `keep-awake sleep inhibitor stopped` | Nothing is wrong. The first is on purpose: this T3 Code must not find your own Claude Code. |
| `start` says that a port is in use | It says which one, and how to use another. |
| `the updater: not running` | Everything else works. Run `start`: it brings the updater back and touches nothing else. |

The whole logs are in `~/foldbots-test/logs`.

## 7. Stop

```sh
scripts/first-bot.sh stop
```

You see `Stopped: no process and no mount of the test is left.` In a test [with no wall](#with-no-wall) it speaks of your own processes alone. If something is left, it says what. If the connection drops while it works, it goes on to its end, and so does `clean` after your `yes`. The conversation is kept, and `start` brings it back.

## 8. Delete it all

```sh
scripts/first-bot.sh clean
```

It stops everything, shows what is in the test folder, and asks. Type `yes`. It deletes `~/foldbots-test`, and the unit of [`autostart`](#start-by-itself-with-the-computer) if you turned it on, and nothing else: what the bots made in the app did stays in `~/FoldBots`, and in the folders of yours that you gave them. If you want something the bot made, copy it first.

What the build made stays in this repository's folder: `target`, `node_modules` and `.cache`.

It does not end your Claude login, and the token the bot had stays valid until it expires. If you have a doubt about the bot, read on.

## 9. If you think the token got out

`clean` deletes the folder. It does not make the token invalid. Only Anthropic can do that, when you sign out there:

1. Run `scripts/first-bot.sh stop`.
2. Open claude.ai in a browser. The mobile apps do not have this. Choose your initials at the lower left, then Settings, then Account, then **Log out of all devices**. It signs you out everywhere: browsers, apps and Claude Code. To end Claude Code alone, find it on the same page under "Where you're logged in" and choose "Log out" in its menu. If it is not there, look in Settings, under Claude Code, for the trash can.
3. Sign in to Claude Code again.
4. Look at what is connected to your account, such as mail or files, for anything you did not do.

These steps are from [Anthropic's help page](https://support.claude.com/en/articles/10310342-how-do-i-log-out-of-all-active-sessions), read in December 2026. It does not say how soon a token that someone copied stops working, and it was not tried here. `/logout` in Claude Code signs you out too, but its documentation does not say that a copied token stops working, so do not rely on it alone.

## 10. Get a newer version

With the test running, open `Ajustes` in the app, and then `Atualização`. The page looks for a newer version by itself, and says what changed. Press `Atualizar`, and then the same button again when it says `Confirmar: atualizar`. A press in its first second does nothing. The page shows three steps, and at the end it loads itself again and says `O FoldBots está na versão de` and the day. You can close it meanwhile. While the first two steps run, `Cancelar a atualização` ends it, and nothing changed.

**If `Atualização` is not there,** your version is from before the button. Type this once, and from then on the button is there:

```sh
git pull
scripts/first-bot.sh update
```

`scripts/first-bot.sh update` does the same as the button, at any time. It looks for a newer version, says of which day it is, and asks. Type `yes`. Either way, this is what happens:

1. **It prepares the new version, and everything goes on working.** The first time takes as long as the first `setup`, and later times less. You can close the terminal: it goes on. To end it, press Ctrl-C or run `stop` (which also stops the test). Nothing changed then.
2. **It changes to it.** Everything stops, the conversations are copied, and the new version starts. The page connects by itself, and loads itself again. If you wrote something and did not send it, the page waits, and says so. A bot that is at work stops in the middle, and what becomes of that depends on what it was doing:
   - **It was at a task.** The task goes on by itself in the new version, from the step it was at, whatever the bot was doing in it. Do not ask it again, or the work is done twice. What you asked for in a version from before there were tasks goes on too, and is not in `Tarefas`.
   - **It was writing an answer.** It goes on by itself in the new version: the half answer stays on the page, and the whole one comes after it.
   - **It waited for a permission.** The card closes, and nothing of what it asked for is done. A task then goes on by itself, as above. What was no task does not go on: ask it again.
   - **It waited for your answer to a question.** The question still waits, and it goes on when you answer.
   - **It had not begun to answer your message.** That message waits until you write another one. If it was your answer to a task that had steps left, it goes on by itself.

At the end the terminal says `Updated: version 2, of ...`. No device needs a new link.

**If you asked the bot to ask you first (section 5), do it again now.** The new version has a `central.json` of its own, without the line `asksFirst`, so the bot acts without asking until you put the line in that file and run `restart-server`. `update` does not say so.

The bots you made in the app come along, with their conversations. If your test is from before the app could make bots, it can after this, and you need no new `setup`: load the page again.

If something fails while it prepares, it says what, and nothing changed. If the new version does not start, the one from before starts again by itself, with every conversation. If the computer goes off in the middle, run `start`: it starts a whole version, and says which when it had to go back.

**If your test is from before `update` was there,** run `git pull` in this folder once, and then `scripts/first-bot.sh update`. There is no need to stop it or to set it up again. After that, do not go back in this folder to a commit from before `update` was there: its `start` knows no versions, and while your old test is still on the disk it opens that one, with its old conversations and its old list of devices. A device that you removed since would be let in again, and what is written there does not show in the new version.

`update` never touches this folder. It has a copy of the source of its own, in `~/foldbots-test/update`, and takes what is on the branch `main` of the address that `setup` printed. Both are in `~/foldbots-test/update/from`. It only goes forward: a version that does not come after yours is refused. What it keeps to build with takes some 2.5 GB on the disk, and each version some 700 MB. It asks for 6 GB the first time, and says so if there is less. It does not change your copy of Claude Code: `setup` does, after a `git pull` here.

The page is made with Flutter, which mise brings by itself the first time, for your user alone: a download of 1.5 GB, and some 4 GB on the disk when it is done, with 1.5 GB more while it unpacks. On a loaded computer that alone took four minutes. The first build also downloads the letters of other alphabets and the emoji, 36 MB, from Google's font servers, and checks each. Later builds use what is there. When one of these cannot be downloaded, the update says so, and nothing changed. The page itself asks nothing of anyone but your computer.

The other commands act on the version that runs, whatever is in this folder.

**The updater.** `start` also runs a small program that waits until the app asks for a newer version, and then does what `update` does, one update at a time. It never looks for a version by itself, and it takes only what is on the branch above and comes after yours. When a part of the test ends and you did not type `stop`, it starts everything again, at most once in five minutes. If nothing starts, it tries again after longer and longer, ten minutes at most. When T3 Code found a Claude Code or a Codex outside the bot's walls, or did not say clearly that it found none, it does not try again: `status` says so, `logs/found.log` in the test's folder says why, and the next start is yours.

## 11. Go back

```sh
scripts/first-bot.sh back
```

This brings back the version from before the last update, with the conversations as they were then. It says what you lose, and asks:

- Every message, answer and notice since the update is gone, and so is every bot made or changed in the app since.
- What the bots did in their folders stays, so the files can be ahead of the conversation.
- Every device goes out, and needs a new link. A phone that you removed after the update would otherwise be back in. The last line is the first new link.

Count on going back once. The version from before the last is deleted ten minutes after an update. What you left stays on the disk until ten minutes after the next `update` is done, which brings the newest version again. After a `setup` it stays until the new version has run for ten minutes.

## What is not proven

- **Your real login and a real model.** The rehearsal of this page (`mise run first-bot`) uses the real T3 Code, the real services and the real Claude Code program, with a made-up login and a made-up model. Your first test is the first time that the real ones answer.
- **What a real model says.** The rehearsal's answers are written in advance. A real bot words them in its own way, and may do a thing differently from what this page says.
- **That a real bot tells you its steps,** and only for work that has some. It is told to. The rehearsal's bot does it because its model is written so.
- **A login that is renewed while the bot works.** It was tried only with made-up logins.
- **A phone.** The rehearsal opens the page in a window of a phone's size, on the same computer, and not through SSH.
- **Another computer than Linux** on a 64-bit Intel or AMD processor. `setup` refuses it.
- **More than two bots at once, or days of use.** The rehearsal makes one bot in the app, in a new folder.
- **A bot in a folder of yours, by a real model.** The tests do it with made-up folders.
- **What the token opens besides the model,** and how soon it stops working after you sign out.
- **A test with no wall, with your real login.** Its own rehearsal (`mise run first-bot-no-wall`) has one short conversation, with a made-up login and a made-up model.
- **That a bot keeps your token to itself.** It does not have to. This is why nothing private goes in its folder.
