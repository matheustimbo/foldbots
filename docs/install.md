# Install FoldBots on your computer, and open it on your phone

This page is for the person who owns the computer. You type a few commands and copy a few lines. Nothing
here needs you to program.

There are two parts. After the first, FoldBots opens in the browser of this computer. After the second, it opens on
your phone too, wherever you are, through Tailscale. You can stop after the first.

The names on this page are made up. Where it says `machine.example-tailnet.ts.net`, yours says something else.

## Before you start

- A computer with Linux that stays on. When it sleeps or is off, no device reaches FoldBots.
- An account on that computer that only you use. **This page is not for a computer where other people have
  accounts**: while FoldBots is stopped, one of them could take its place and your phone would not notice.
- Two things from whoever built FoldBots for you: the program `foldbots-central`, and a folder called `web` with the
  pages of the app. (To build them yourself, in a copy of this repository: `cargo build --release -p central`
  makes `target/release/foldbots-central`, and `mise run app-web` makes `apps/app/build/web`, which is the
  folder `web`. The second does not bring Flutter: it needs the version that `.fvmrc` names, from PATH, from fvm, or
  in the folder that `FOLDBOTS_FLUTTER` names, and says so when it finds none.)

## Part 1: this computer

### 1. Make a folder only you can open

```bash
mkdir -m 700 ~/.foldbots
```

Put `foldbots-central` and the folder `web` in it, and close the pages to everyone else's changes:

```bash
chmod -R u+rwX,go-w ~/.foldbots/web
```

**Keep these out of every folder a bot works in.** A bot that could change the pages could change what you see when it
asks you for permission.

### 2. Write the settings

Make the file `~/.foldbots/central.json` with this in it. Put your own user name where it says `ana`, twice. `space`
is what you call the place, and `machine` what you call the computer inside the app.

```json
{
  "store": "/home/ana/.foldbots/store/central.db",
  "web": "/home/ana/.foldbots/web",
  "listen": "127.0.0.1:4780",
  "space": "Home",
  "machine": "Tower",
  "bots": []
}
```

Close the file to everyone else:

```bash
chmod 600 ~/.foldbots/central.json
```

### 3. Start it

```bash
~/.foldbots/foldbots-central --config ~/.foldbots/central.json
```

It says `listening on ws://127.0.0.1:4780` and goes on running. Leave that window open: closing it stops FoldBots.
After the computer restarts, give this command again.

### 4. Let this computer's browser in

In a second window:

```bash
~/.foldbots/foldbots-central pair --config ~/.foldbots/central.json
```

It prints a link. Open the link that says `On this computer`. The page says that this device was authorised, and
FoldBots opens. The link works once, and for 5 minutes. For another, give the command again.

This computer is done.

## Part 2: your phone

Your phone reaches the computer through Tailscale, a private network between your own devices. Install Tailscale on both,
and sign in to **the same account** on both, before you go on.

### 5. Look at the computer's name, and change it now if it is private

Open the [list of machines](https://login.tailscale.com/admin/machines) in Tailscale and find this computer.

**What the next step costs: its name becomes public, for good.** The padlock your phone's browser asks for comes from a
public register, where anyone can read the name of every machine that has one. They read the name and nothing else:
it does not let them in, and it does not show what you do. It cannot be taken back.

If the name says something you would not put on a wall (your full name, your employer, your street), change it first: the
menu beside the machine, **Edit machine name**, take the mark off **Auto-generate from OS hostname**, and write something
plain, such as `tower`. The second part of the address, which names your network, becomes public too.

Changing it later is possible, and then every phone has to be let in again: to a browser, another name is another place.

### 6. Turn on HTTPS

On Tailscale's [DNS page](https://login.tailscale.com/admin/dns): turn on **MagicDNS** if it is off, and then **Enable HTTPS**
under **HTTPS Certificates**. It asks you to agree to what step 5 says.

### 7. Point Tailscale at FoldBots

First see what this computer already shows through Tailscale:

```bash
tailscale serve status
```

**If any line says `Funnel on`**, this computer is open to the whole internet. That has to be off before you go on.
The command below takes away all that was shown at that door, and not the opening to the internet alone: **if you
need what is there, stop here** and do not give it.

```bash
sudo tailscale funnel --https=443 off
```

Put the number the line has after the name in place of `443` when it has one, and write `--tcp=` in place of `--https=`
when the line has `tcp://` in it. Then look again, until no line says `Funnel on`. If it says `Funnel on` with no
address and `No serve config` beside it, a `tailscale funnel` runs in a terminal of yours: the command above fails, and
`Ctrl-C` in that terminal ends it.

**If it says `No serve config`**, there is nothing. Give this command. The number is the one in `listen`:

```bash
sudo tailscale serve --bg 4780
```

`sudo` asks for your password on this computer. Without it Tailscale answers `Access denied` and `Use 'sudo tailscale
serve --bg 4780'`. It also offers `--operator`, so that it does not ask again. Leave that alone: any program of yours could
then open this computer to the internet without asking you.

It prints an address like `https://machine.example-tailnet.ts.net`. It goes on after the computer restarts. What it costs: every
device on your Tailscale network can now open the page. None gets further than the page without a link of yours.

**If it shows something else already**, decide before you go on. Your phone's browser gives what lets it into FoldBots to
**everything** this computer shows under its name, by whatever door. Whoever runs what is already there could take it, and
get into FoldBots as your phone.

- You trust all that is there as much as FoldBots itself: leave it as it is and use another door, `8443`. The address then
  ends in `:8443`, in the next step too. First look in what `tailscale serve status` showed: if a line already has
  `:8443`, the command below can replace what is there without asking, so take a number that no line has, such as
  `10000`, here and in the next step.

  ```bash
  sudo tailscale serve --bg --https=8443 4780
  ```

- You do not: **stop here.** This version has no safe way for the phone beside it. FoldBots goes on working on this computer.

Three things never to do afterwards:

- **Never use `tailscale funnel` for FoldBots.** It shows the computer to the whole internet.
- **Never use `--tcp` or `--tls-terminated-tcp` for the number of FoldBots**, with `serve` or with `funnel`. FoldBots refuses
  what comes from the internet by a mark that Tailscale puts on web pages, and these two put none: only the links you
  give would keep strangers out.
- **Show no program you do not trust under this same computer's name**, by any door, for the reason above.

### 8. Tell FoldBots its address

Open `~/.foldbots/central.json` and add this line **right below the first one, the `{`**, with the address step 7 printed.
Write nothing after the name, not even a `/`, and keep the comma at the end:

```json
  "address": "https://machine.example-tailnet.ts.net",
```

The whole file then looks like this:

```json
{
  "address": "https://machine.example-tailnet.ts.net",
  "store": "/home/ana/.foldbots/store/central.db",
  "web": "/home/ana/.foldbots/web",
  "listen": "127.0.0.1:4780",
  "space": "Home",
  "machine": "Tower",
  "bots": []
}
```

Stop FoldBots (`Ctrl-C` in its window) and start it again, as in step 3. If it does not start, read what it says:

- `` expected `,` or `}` `` or `trailing characters`: the line is in the wrong place, such as the end of the file. Put it
  right below the `{`.
- Something about `address`: compare the line with the one above. `https://`, small letters, no `/` at the end.

### 9. Let the phone in

1. On the phone, open the Tailscale app and see that it is on.
2. On the computer, give the command of step 4 again. It now prints two links and a square code.
3. Point the phone's camera at the square code, and open the link it shows. The first time may take some seconds, while
   Tailscale gets the padlock.
4. The page says **Pronto. Este aparelho foi autorizado** ("Done. This device was authorised") and FoldBots opens. The
   window on the computer says which device came in.
5. Reload the page on the phone. It must open without asking for a link.

If the window on the computer names a device that is not yours, take it out with the command it prints.

### 10. Put it on the iPhone's home screen

1. In **Safari** on the iPhone, with FoldBots open: the **Share** button, then **Add to Home Screen**, then **Add**.
2. Close Safari, and open FoldBots by its new icon.
3. If it opens on your bots, you are done.
4. If it says **Este aparelho ainda não foi autorizado** ("This device was not authorised yet"), the iPhone keeps the
   icon apart from Safari, and this version has no way to let the icon in. Nothing is broken: go on in Safari, and tell
   whoever looks after FoldBots.

FoldBots has no picture of its own yet, so the iPhone makes the icon from the page.

### 11. Check it, once

1. On the computer, `~/.foldbots/foldbots-central devices --config ~/.foldbots/central.json`. The phone's lines say
   `over the network`.
2. On the phone, reload the page. Then turn flight mode on, wait a minute, and turn it off. FoldBots comes back by itself,
   and asks for no link.
3. On **another computer** of your Tailscale network, if you have one, with your address (and its `:8443`, if it has one):

   ```bash
   curl -i -H 'Host: 127.0.0.1:4780' https://machine.example-tailnet.ts.net/
   ```

   The first line has `403`, and the last says `this host is this computer's own, and a proxy passed it on`. If you get a page
   instead, your Tailscale does not mark what it passes on, and FoldBots takes other devices for this computer. Close
   the way, as the table below says, and tell whoever looks after FoldBots.
4. On this computer, `tailscale funnel status`. **No line says `Funnel on`.** FoldBots' own line is there, and ends in
   `(tailnet only)`.
5. Take the phone out, with the command in the table below. Its page says at once **Este aparelho foi removido** ("This device was
   removed"). Then let it in again, by step 9.

## The update button

FoldBots can bring a newer version of itself when you press a button in the app, if an updater runs on this computer.
Tell it where the updater's folder is, by a line in `~/.foldbots/central.json`, right below the `{`:

```json
  "update": { "folder": "/home/ana/foldbots-test/update" },
```

Start FoldBots again. That folder is the only thing you can set: where a version comes from is the updater's own
business, and no device can change it. Without the line there is no button, and nothing else is different.

- **Any device that is in can start an update.** Every other device then sees which one did, until someone dismisses it.
- While the updater is not running, nobody can start one from the app. The rest works as always.

## What this page does not protect you from

FoldBots takes requests from your own devices alone, and checks each. But `foldbots-central` runs as you, with nothing
around it. **Were there a mistake in it that let someone run a program of theirs in its place, that program could do on this
computer what you can**, also read the key with which FoldBots speaks to T3 Code. The parts of FoldBots check what
they ask of each other, which helps when one is made to ask for something wrong, and does not help against that. So let in
only devices of your own, and leave Tailscale Funnel off.

## Afterwards

| You want to | Do this |
|---|---|
| See which devices are in | `~/.foldbots/foldbots-central devices --config ~/.foldbots/central.json` |
| Take one out, such as a lost phone | `~/.foldbots/foldbots-central remove <id> --config ~/.foldbots/central.json`, with the `id` from the list. It loses access at once, and no other does |
| Close the way through Tailscale | `sudo tailscale serve --https=443 off` (or `8443`), take the `address` line out, and start FoldBots again |

| The phone says | Look at |
|---|---|
| The browser finds no such address, or waits for ever | Is Tailscale on, on the phone and on the computer? Is it the same account? |
| `this host is not the service's` | The `address` line is missing or is another address than the phone opens, or FoldBots was not started again |
| `Não foi possível falar com o serviço` ("could not reach the service") | Is the computer on, and is FoldBots running? The page goes on trying |
| Error `502` | Tailscale works and FoldBots does not run: step 3 |

A phone that is not used for 90 days is forgotten, and needs a new link.

FoldBots never runs a `tailscale` command and changes nothing in Tailscale. All of it is in your hands, by the steps above.
