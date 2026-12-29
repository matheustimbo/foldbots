#!/usr/bin/env bash
# The checks of scripts/first-bot.sh itself, with stand-ins for the engine and the two services
# (scripts/first-bot-stand-in.mjs): what it refuses, what it keeps, what it prints and what it leaves.
# No bot runs and nothing is built, so it takes one to two minutes, most of it the cases that wait as long
# as `stop` does. The whole path with the real programs is scripts/first-bot-rehearsal.sh. Each case
# has a folder and ports of its own, and many run at once.
# shellcheck disable=SC2329 # The cases are called by name.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# shellcheck source=scripts/leftovers.sh
source scripts/leftovers.sh
# shellcheck source=scripts/turn.sh
source scripts/turn.sh

node="$(command -v node)" || { echo "this needs node. Run it with: mise run first-bot-check" >&2; exit 1; }
# All of it takes a turn among the heavy suites of this computer. Named tests are a quick look, and take none.
[ "$#" -gt 0 ] || take_turn first-bot-check
# Short, so that a case has room for the socket of a bot made in the app.
LAB="$(mktemp -d /var/tmp/foldbots-check.XXXXXX)"
guard first-bot-check

# --- What a case has -------------------------------------------------------------------------------

# A home with a made-up login, built programs that are stand-ins, and two ports. $1 names the case, and
# $2 its folder: a short one, since the script takes no path a socket has no room in.
lab() {
  at="$LAB/$2"
  test="$at/test"
  # What the case types, the programs that are built already, the step at which an update is to stay, and
  # after how many seconds old versions go. Then what the first version says that it changed.
  script="$root/scripts/first-bot.sh" built="$at/built" hold='' keep='' first_changes=''
  mkdir -m 700 "$at" "$at/home" "$at/home/.claude" "$at/orders" "$at/path"
  mkdir -p "$at/built/bin" "$at/built/engine-program" "$at/built/web"
  printf 'MADE-UP-LOGIN-%s\n' "$1" >"$at/home/.claude/.credentials.json"
  chmod 600 "$at/home/.claude/.credentials.json"
  # Neither value has a word in it that the script's filter looks for.
  printf 'MADE-UP-login-%s\n' "$2" >"$at/orders/session"
  printf 'MADE-UP-knock-%s\n' "$2" >"$at/orders/pairing"
  printf 'MadeUpCodeOfALink-%03d\n' "$((RANDOM % 1000))" >"$at/orders/code"
  local name
  for name in foldbots-launch foldbots-gitfilter jail-entry; do cp /usr/bin/true "$at/built/bin/$name"; done
  stand_in engine "$at/built/engine-program/t3"
  stand_in node "$at/built/bin/foldbots-node"
  stand_in server "$at/built/bin/foldbots-server"
  echo '<!doctype html>' >"$at/built/web/index.html"
  # `claude` on PATH is a shortcut to a shortcut, as on a machine that switches between accounts.
  cp "$LAB/claude" "$at/path/the-program"
  printf '#!/bin/bash\nexec some-switch claude "$@"\n' >"$at/path/claude"
  mkdir "$at/path/system"
  printf '#!/bin/bash\nexport A=1\nexec %s/path/the-program "$@"\n' "$at" >"$at/path/system/claude"
  chmod 755 "$at/path/claude" "$at/path/system/claude"
  made_up_systemd
  # The jail itself never runs here, so whether this computer lets one start is a case's own to say.
  printf '#!/bin/sh\nprintf "%%s\\n" "$@" >"$0.asked"\n' >"$at/bwrap"
  chmod 755 "$at/bwrap"
  page=$((ports + 2 * $2)) engine=$((ports + 2 * $2 + 1))
}

# Finds five hundred ports for this run, and keeps them from another run of this check for as long as this
# one goes on: it holds the last of them. They are below those that the kernel gives to whoever asks
# for any port, so no other program gets one by chance.
hold_ports() {
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const net = require("net"), parent = process.ppid;
    const free = (port) => new Promise((yes) => {
      const server = net.createServer().on("error", () => yes(null)).listen(port, "127.0.0.1", () => yes(server));
    });
    (async () => {
      const first = Math.floor(Math.random() * 40);
      for (let tried = 0; tried < 40; tried++) {
        const from = 12000 + 500 * ((first + tried) % 40);
        const held = await free(from + 499);
        if (!held) continue;
        const others = await Promise.all(Array.from({ length: 499 }, (_, at) => free(from + at)));
        await Promise.all(others.map((server) => server && new Promise((done) => server.close(done))));
        if (others.every(Boolean)) {
          setInterval(() => process.ppid === parent || process.exit(), 500);
          return require("fs").writeFileSync(process.argv[1], `${from}\n`);
        }
        held.close();
      }
      process.exit(1);
    })()' "$1"
}

# A program that says it is Claude Code, and in the same line what it was asked with: the names in its
# environment, the home it got, and which network it is in. It is in C since the script takes only a
# compiled program, and a computer that builds this repository has a C compiler: Rust links with it.
made_up_claude() {
  cc -x c -o "$1" - <<'END'
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
extern char **environ;
int main(void) {
  char network[64] = "";
  if (readlink("/proc/self/ns/net", network, sizeof network - 1) < 0) return 1;
  printf("9.9.9 (Claude Code) names:");
  for (char **one = environ; *one; one++) printf(" %.*s", (int)strcspn(*one, "="), *one);
  printf("; home: %s; network: %s.\n", getenv("HOME"), network);
}
END
}

# `systemctl` and `loginctl` for every case, so that none reaches those of who runs this check. They keep what
# was enabled as systemd does, by a link, and write down what they were asked. An order `no-systemd` is a
# computer where no manager of the user answers, `linger` one where the user's services start at the boot.
made_up_systemd() {
  cat >"$at/path/systemctl" <<SYSTEMCTL
#!/bin/bash
orders=$(printf %q "$at/orders") units=$(printf %q "$at/home/.config/systemd/user")
SYSTEMCTL
  cat >>"$at/path/systemctl" <<'SYSTEMCTL'
[ ! -e "$orders/no-systemd" ] || { echo "Failed to connect to bus: No such file or directory" >&2; exit 1; }
[ "$1" = --user ] || exit 1
shift
echo "$*" >>"$orders/systemctl"
unit="${!#}" link="$units/default.target.wants/${!#}"
case "$1" in
  show | daemon-reload) ;;
  enable) [ -f "$units/$unit" ] && mkdir -p "${link%/*}" && ln -sfn "$units/$unit" "$link" ;;
  disable) rm -f -- "$link" ;;
  is-enabled) [ -L "$link" ] ;;
  is-failed) [ -e "$orders/unit-failed" ] ;;
  reset-failed) rm -f -- "$orders/unit-failed" ;;
  *) exit 1 ;;
esac
SYSTEMCTL
  cat >"$at/path/loginctl" <<LOGINCTL
#!/bin/bash
orders=$(printf %q "$at/orders")
LOGINCTL
  cat >>"$at/path/loginctl" <<'LOGINCTL'
echo "$*" >>"$orders/loginctl"
[ "$1" = show-user ] || exit 1
if [ -e "$orders/linger" ]; then echo yes; else echo no; fi
LOGINCTL
  chmod 755 "$at/path/systemctl" "$at/path/loginctl"
}

stand_in() {
  printf '#!/bin/bash\nexec %q %q %q %q "$@"\n' "$node" "$root/scripts/first-bot-stand-in.mjs" "$1" "$at/orders" >"$2"
  chmod 755 "$2"
}

# Runs a command with what a person has in the environment, and nothing of this one's. Two of the
# values are the owner's own, and no concern of the test: another model server, and a private word.
# Signals are as a terminal leaves them: under `nohup` this check is deaf to HUP, and so would the script be.
as_owner() {
  exec env -i --default-signal HOME="$at/home" PATH="$at/path:$at/path/system:/usr/bin:/bin" LANG=C.UTF-8 \
    ANTHROPIC_BASE_URL=http://127.0.0.1:9 OWNERS_OWN=MADE-UP-word FOLDBOTS_TEST="$test" FOLDBOTS_TEST_BUILT="$built" \
    FOLDBOTS_TEST_PAGE_PORT="$page" FOLDBOTS_TEST_ENGINE_PORT="$engine" FOLDBOTS_TEST_SOURCE="$at/published" \
    FOLDBOTS_TEST_BWRAP="$at/bwrap" ${hold:+FOLDBOTS_TEST_HOLD="$hold"} ${keep:+FOLDBOTS_TEST_KEEP="$keep"} "$@"
}

# The script as a person runs it, with no terminal. What it says goes to $said, how it ended to $code.
run() {
  code=0
  said="$(as_owner "$script" "$@" 2>&1 </dev/null)" || code=$?
  printf '$ %s (%s)\n%s\n' "$*" "$code" "$said"
}

# git for a case's own repositories: none of the settings of who runs this, and no maintenance that
# goes on in the background and changes files while the case looks at them.
own_git() {
  env -i PATH=/usr/bin:/bin HOME="$at/home" GIT_CONFIG_NOSYSTEM=1 git -c maintenance.auto=false -c gc.auto=0 \
    -c user.name=lab -c user.email=lab@example.invalid -c init.defaultBranch=main "$@"
}

is() { [ "$code" -eq "$1" ] || die "ended with $code, and not $1"; }
says() { grep -qF -- "$1" <<<"$said" || die "does not say: $1"; }
hides() { ! grep -qF -- "$1" <<<"$said" || die "says what it must not"; }
die() { echo "FAIL: $1" >&2; exit 1; }
mode() { stat -c %a "$1"; }
pid() { cat "$test/pids/$1"; }
runs() { kill -0 "$1" 2>/dev/null; }

# Waits five minutes at most, or $patience seconds, until the rest is true. It is so long for a computer
# that is very busy.
patience=300
until_true() {
  local until=$((SECONDS + patience))
  until "$@"; do
    [ "$SECONDS" -lt "$until" ] || die "waited in vain for: $*"
    sleep 0.05
  done
}
# What the script started in this case, and the script itself.
pieces() { naming "FOLDBOTS_FIRST_BOT=$test"; }
# The updater names the test too, and stays.
no_script() { [ -z "$(comm -23 <(naming "FOLDBOTS_TEST=$test" | sort) <(naming "FOLDBOTS_UPDATER=$test" | sort))" ]; }

# --- The cases --------------------------------------------------------------------------------------

setup_writes_a_private_folder_and_never_the_login() {
  run setup
  is 0
  says "start"
  [ "$(mode "$test")" = 700 ] || die "the folder is open"
  local file
  for file in node.json policy.json central.json; do
    [ "$(mode "$test/v/1/$file")" = 600 ] || die "$file is open"
    "$node" -e 'JSON.parse(require("fs").readFileSync(process.argv[1]))' "$test/v/1/$file" || die "$file is not JSON"
  done
  # The page's service asks for a newer version in the updater's folder, which is there, and private, before it starts.
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const [test] = process.argv.slice(1), { update } = JSON.parse(require("fs").readFileSync(`${test}/v/1/central.json`));
    require("assert").deepStrictEqual(update, { folder: `${test}/update` })' "$test" || die "the page cannot ask for an update"
  [ "$(mode "$test/update")" = 700 ] || die "the updater's folder is open"
  # All that the bot is given, whole: one thing more or less in either file is another bot.
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const [test, home, engine] = process.argv.slice(1), at = `${test}/bots/lia`, one = `${test}/v/1`;
    const same = (name, wanted) => require("assert").deepStrictEqual(JSON.parse(require("fs").readFileSync(`${one}/${name}`)), wanted);
    same("policy.json", { format: 1, revision: 1, bots: { lia: { launch_budget: 0, projects: {} } } });
    same("node.json", {
      format: 1, run: `${test}/run`, launcher: `${one}/bin/foldbots-launch`, policy: `${one}/policy.json`,
      upstream: { origin: "https://api.anthropic.com" },
      bots: [{
        id: "lia", provider: "claude-code", model_credential: "claude-login-in-jail", claude_config_dir: `${home}/.claude`, socket_dir: `${at}/exit`,
        launch: {
          project: `${at}/project`, private: `${at}/private`, state: `${at}/state`, home, read_only: [`${test}/claude`],
          env: [["HOME", `${at}/state`], ["LANG", "C.UTF-8"]], provider: `${test}/claude/claude`, protect: [".claude", ".mcp.json"], label: test,
          tools: { bwrap: "/usr/bin/bwrap", gitfilter: `${one}/bin/foldbots-gitfilter`, entry: `${one}/bin/jail-entry`, git: "/usr/bin/git" },
        },
      }],
      app: {
        home: `${test}/app`, never: JSON.parse(require("fs").readFileSync(`${one}/node.json`)).app?.never,
        not_searched: [],
        models: { strongest: "claude-opus-5-6", fastest: "claude-sonnet-5-6" },
        bot: {
          provider: "claude-code", model_credential: "claude-login-in-jail", claude_config_dir: `${home}/.claude`,
          launch: {
            home, read_only: [`${test}/claude`], env: [["LANG", "C.UTF-8"]], provider: `${test}/claude/claude`, label: test,
            tools: { bwrap: "/usr/bin/bwrap", gitfilter: `${one}/bin/foldbots-gitfilter`, entry: `${one}/bin/jail-entry`, git: "/usr/bin/git" },
          },
        },
      },
      engine: { endpoint: `http://127.0.0.1:${engine}`, session: `${test}/keys/engine-node`, base_dir: `${one}/engine`, model: "claude-opus-5-6" },
    })' "$test" "$at/home" "$engine" || die "the bot is given something else"
  ! grep -rqF MADE-UP-LOGIN "$test" || die "the login was copied"
  hides MADE-UP-LOGIN
  cmp -s "$at/path/the-program" "$test/claude/claude" || die "the copy is not the program behind the shortcuts"
  says "shortcut"
  # The copy was asked for its version with these names alone, an empty home of the test, and no network.
  local network
  says "(Claude Code) names: PATH HOME CLAUDE_CONFIG_DIR; home: $test/"
  network="$(sed -n 's/.*; network: \(.*\)\.$/\1/p' <<<"$said")"
  [ -n "$network" ] && [ "$network" != "$(readlink /proc/self/ns/net)" ] || die "it was asked with the network"
  [ -d "$test/bots/lia/project/.git" ] || die "no sample project"
  # What the page's service reads and starts is in the test folder, so no bot made in the app has any of it.
  forbids 1 "$test" || die "a bot made in the app may have the test folder"
  [ "$(mode "$test/app")" = 700 ] || die "the folder of the bots made in the app is open"
}

# Whether version $1 keeps the bots made in the app out of folder $2.
forbids() {
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e 'const [file, folder] = process.argv.slice(1); process.exit(JSON.parse(require("fs").readFileSync(file)).app?.never.includes(folder) ? 0 : 1)' "$test/v/$1/node.json" "$2"
}
# Where version $1 does not search for links, as JSON.
not_searched() {
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e 'console.log(JSON.stringify(JSON.parse(require("fs").readFileSync(process.argv[1])).app?.not_searched))' "$test/v/$1/node.json"
}
takes_bots() { grep -q '"app": {' "$test/v/$1/node.json"; }

# Each shell says it in its own way, and so does the terminal that `setup` is typed in. What a startup file
# prints, starts or cannot do is no matter.
setup_finds_the_programs_of_every_shell() {
  local own="$at/home" one before
  # shellcheck disable=SC2016 # They are the shells' own words.
  printf '#!/bin/bash\nHOME=%q\n. "$HOME/.zshrc"\neval "$2"\n' "$own" >"$at/path/zsh"
  chmod 755 "$at/path/zsh"
  # shellcheck disable=SC2016 # They are the startup files' own words.
  {
    printf 'case $- in *i*) ;; *) return ;; esac\necho "Good morning"\nexec -a left-by-the-shell sleep 300 &\nPATH="$HOME/flutter/bin:$PATH"\n' >"$own/.bashrc"
    printf 'PATH="$HOME/miniconda3/bin:$HOME:.:relative/bin::$PATH"\necho "${OWNERS_OWN-nothing}" >"$HOME/heard"\n' >"$own/.bash_profile"
    printf 'PATH="$HOME/zig \\"0.16\\":$PATH"\n' >"$own/.zshrc"
  }
  code=0
  said="$(as_owner SHELL="$at/path/zsh" PATH="$own/typed/bin:$at/path:$at/path/system:/usr/bin:/bin" "$script" setup 2>&1 </dev/null)" || code=$?
  is 0
  for one in flutter/bin miniconda3/bin 'zig "0.16"' typed/bin; do forbids 1 "$own/$one" || die "it does not know of $one"; done
  # With the home itself no bot would have any folder.
  for one in "$own" "$own/" . "" relative/bin; do ! forbids 1 "$one" || die "it forbids \"$one\""; done
  [ "$(cat "$own/heard")" = nothing ] || die "a startup file got what is in the environment"
  [ -z "$(naming left-by-the-shell)" ] || die "what a startup file began still runs"
  # What the owner wrote there holds, and what was once found: another terminal may not know of it.
  # Their editor leaves no end of line, and the next setup finds one more.
  printf '%s' "$own/Private" >>"$test/never"
  # shellcheck disable=SC2016 # It is the shell's.
  printf 'PATH="$HOME/later/bin:$PATH"\n' >>"$own/.bashrc"
  run setup
  is 0
  for one in 'zig "0.16"' typed/bin Private later/bin; do forbids 2 "$own/$one" || die "it forgot $one"; done
  before="$(cat "$test/never")"
  run setup
  is 0
  [ "$before" = "$(cat "$test/never")" ] || die "the list grew with nothing new to it"
}

# The folders of the owner's agents, one of them a link to another disk. A test from before gets them with its
# next update, which the new version's own script makes.
update_leaves_the_folders_of_the_agents_out_of_the_search() {
  versions
  run setup
  is 0
  [ "$(not_searched 1)" = "[]" ] || die "it names a folder that is not there"
  # As a version from before this has it.
  sed -i '/^    "not_searched": /d' "$test/v/1/node.json"
  mkdir -p "$at/home/.t3/worktrees" "$at/disk"
  ln -s "$at/disk" "$at/home/.t3/artifacts"
  run start
  is 0
  publish 2
  run update --yes
  is 0
  [ "$(not_searched 2)" = "[\"$at/home/.t3/artifacts\",\"$at/home/.t3/worktrees\"]" ] || die "the update names $(not_searched 2)"
  run stop
  is 0
}

# bash looks for programs in such a folder too, although the `~` is written as it is.
setup_finds_the_programs_behind_a_tilde() {
  # shellcheck disable=SC2016,SC2088 # They are the startup file's own words.
  printf 'PATH="$PATH:~/devtools/bin:~%s/more/bin:~"\n' "$(id -un)" >"$at/home/.bashrc"
  run setup
  is 0
  local one
  for one in devtools/bin more/bin; do forbids 1 "$at/home/$one" || die "it does not know of $one"; done
  ! forbids 1 "$at/home" || die "it forbids the home, and with it every folder"
}

# The owner runs the scripts of this folder, and nothing walls them in.
setup_keeps_the_bots_out_of_the_folder_it_is_typed_in() {
  versions
  mkdir "$at/home/code"
  mv "$at/checkout" "$at/home/code/t3-bots"
  script="$at/home/code/t3-bots/scripts/first-bot.sh"
  run setup
  is 0
  forbids 1 "$at/home/code/t3-bots" || die "a bot may write what the owner runs"
}

# A line that closes nothing is one that the owner counts on.
setup_reads_the_owners_own_lines_and_says_which_it_cannot() {
  # shellcheck disable=SC2016 # It is the shell's.
  echo 'PATH="$HOME/later/bin:$PATH"' >"$at/home/.bashrc"
  run setup
  is 0
  # shellcheck disable=SC2016,SC2088 # It is what an owner writes.
  printf '%s\n' '~/Private' '$HOME/Secret' '${HOME}/Third' "   $at/home/Fourth  " "$at/home/Work/*" 'Diary' '# a remark' '' '~/Notes there' '~/My\ Docs' >>"$test/never"
  mkdir "$at/home"/{Private,Secret,Third,Fourth,"My Docs"}
  run setup
  is 0
  local one
  for one in Private Secret Third Fourth; do forbids 2 "$at/home/$one" || die "the line about $one closes nothing"; done
  says "name no folder that is there"
  run status
  says "name no folder that is there"
  says "Work/*; Diary; ~/Notes there; ~/My\\ Docs"
  hides Private
  # What this script put there itself is no mistake of the owner's, whether it is there yet or not.
  hides later/bin
  hides "a remark"
}

# With no newer version nothing else reads the list again.
start_reads_the_owners_list_again() {
  versions
  run setup
  is 0
  echo "$at/home/Private" >>"$test/never"
  code=0
  said="$(as_owner PATH="$at/home/typed/bin:$at/path:$at/path/system:/usr/bin:/bin" "$script" start 2>&1 </dev/null)" || code=$?
  is 0
  says "$at/home/typed/bin"
  says "name no folder that is there"
  forbids 1 "$at/home/Private" || die "what the owner wrote does not count"
  forbids 1 "$at/home/typed/bin" || die "it does not know what the terminal knows"
  forbids 1 "$test" || die "a bot made in the app may have the test folder"
  run stop
  is 0
  run start
  is 0
  hides "$at/home/typed/bin"
  run stop
  is 0
}

# The jail lets no bot write there, and the node takes no such folder for them.
setup_below_a_closed_folder_makes_no_bots_in_the_app() {
  mkdir -m 700 "$at/home/.local"
  test="$at/home/.local/t"
  run setup
  is 0
  ! takes_bots 1 || die "the node would not start"
  says "makes no bots in the app"
  says "is in $at/home/.local, where"
}

# The bot of each socket has a path of its own there, and a longer one would keep the node from starting.
setup_in_a_long_path_makes_no_bots_in_the_app() {
  test="$at/$(printf 'a%.0s' {1..40})"
  run setup
  is 0
  ! takes_bots 1 || die "the node would not start"
  says "makes no bots in the app"
  says "too long"
  run status
  says "too long"
}

setup_says_which_folders_the_app_does_not_show() {
  mkdir -m 775 "$at/home/Shared" "$at/home/.hidden"
  mkdir -m 755 "$at/home/Mine"
  run setup
  is 0
  says "Shared"
  says "chmod go-w"
  hides Mine
  hides .hidden
}

setup_works_on_a_copy_of_the_project() {
  local mine="$at/mine" before
  mkdir "$mine"
  own_git -C "$mine" init -q
  echo one >"$mine/a.txt"
  own_git -C "$mine" add -A
  own_git -C "$mine" commit -q -m one
  echo 'not committed' >"$mine/b.txt"
  before="$(cd "$mine" && find . -type f -exec sha1sum {} + | sort)"
  run setup --project "$mine" --name 'Zé "do" Teste' --model claude-sonnet-5-6
  is 0
  [ "$(cat "$test/bots/lia/project/a.txt")" = one ] || die "the project is not there"
  [ ! -e "$test/bots/lia/project/b.txt" ] || die "what was not committed came too"
  [ -z "$(own_git -C "$test/bots/lia/project" remote)" ] || die "the copy leads back to the original"
  [ "$before" = "$(cd "$mine" && find . -type f -exec sha1sum {} + | sort)" ] || die "the original changed"
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const read = (name) => JSON.parse(require("fs").readFileSync(`${process.argv[1]}/v/1/${name}`));
    if (read("central.json").bots[0].name !== `Zé "do" Teste` || read("node.json").engine.model !== "claude-sonnet-5-6") process.exit(1)' "$test" ||
    die "the answers are not in the files"
}

setup_copies_of_a_part_of_a_repository_only_what_is_committed() {
  local mine="$at/mine" copy="$test/bots/lia/project"
  mkdir -p "$mine/some app" "$mine/new"
  own_git -C "$mine" init -q
  echo .env >"$mine/.gitignore"
  echo of-the-rest >"$mine/rest.txt"
  echo one >"$mine/some app/a.txt"
  own_git -C "$mine" add -A
  own_git -C "$mine" commit -q -m one
  echo KEY=private >"$mine/some app/.env"
  echo 'not committed' >"$mine/some app/b.txt"
  echo KEY=private >"$mine/new/.env"
  # Nothing of this one is committed: there is nothing to copy, and it says so before it makes anything.
  run setup --project "$mine/new"
  is 1
  says "ommit"
  [ ! -e "$test" ] || die "it made the folder"
  run setup --project "$mine/some app"
  is 0
  says "not committed"
  [ "$(cd "$copy" && find . -path ./.git -prune -o -type f -print)" = ./a.txt ] || die "the copy has something else than what is committed there"
  [ "$(own_git -C "$copy" ls-files)" = a.txt ] || die "the copy is no repository of its own"
  [ "$(own_git -C "$copy" rev-list --all --count)" = 1 ] || die "the history of the rest came too"
  [ -z "$(own_git -C "$copy" remote)" ] || die "the copy leads back to the original"
  [ ! -e "$copy.whole" ] || die "the rest of the repository is still there"
}

# A repository keeps what was taken out of it. Each of these is in the original's objects, and none may
# be in the copy's: the bot can read all of them.
setup_copies_nothing_that_was_taken_out_of_the_repository() {
  local mine="$at/mine" copy="$test/bots/lia/project" way
  mkdir "$mine"
  own_git -C "$mine" init -q
  commit() { own_git -C "$mine" add -A -f && own_git -C "$mine" commit -q "$@"; }
  echo one >"$mine/a.txt"
  echo TAKEN-OUT-deleted >"$mine/.env"
  commit -m one
  rm "$mine/.env"
  commit -m 'TAKEN-OUT-words of an old commit'
  echo TAKEN-OUT-never-committed >"$mine/.env"
  own_git -C "$mine" add -f .env
  own_git -C "$mine" rm -q --cached .env
  rm "$mine/.env"
  echo TAKEN-OUT-stash >"$mine/a.txt"
  own_git -C "$mine" stash -q
  echo TAKEN-OUT-amended >"$mine/b.txt"
  commit -m two
  echo two >"$mine/b.txt"
  commit --amend -m two
  own_git -C "$mine" checkout -q -b other
  echo TAKEN-OUT-branch >"$mine/c.txt"
  commit -m other
  own_git -C "$mine" checkout -q --detach
  echo TAKEN-OUT-tag >"$mine/c.txt"
  commit -m tagged
  own_git -C "$mine" tag kept
  own_git -C "$mine" checkout -q main
  mkdir "$mine/ignored"
  echo 'ignored/' >"$mine/.gitignore"
  echo kept >"$mine/ignored/committed.txt"
  commit -m three
  objects() { own_git -C "$1" cat-file --batch-all-objects --batch | grep -aoE 'TAKEN-OUT-[a-z-]+' | sort -u | tr '\n' ' '; }
  [ "$(objects "$mine")" = "TAKEN-OUT-amended TAKEN-OUT-branch TAKEN-OUT-deleted TAKEN-OUT-never-committed TAKEN-OUT-stash TAKEN-OUT-tag TAKEN-OUT-words " ] ||
    die "the case did not plant them all: $(objects "$mine")"
  for way in .git/logs .git/refs/stash .git/ORIG_HEAD; do [ -e "$mine/$way" ] || die "the case has no $way"; done
  run setup --project "$mine"
  is 0
  says "history"
  [ -z "$(objects "$copy")" ] || die "the bot can read: $(objects "$copy")"
  ! grep -rqa TAKEN-OUT "$test" || die "it is in a file of the test"
  [ "$(own_git -C "$copy" ls-files | tr '\n' ' ')" = ".gitignore a.txt b.txt ignored/committed.txt " ] || die "the copy has not what is committed"
  [ "$(own_git -C "$copy" for-each-ref --format='%(refname)')" = refs/heads/main ] || die "the copy has more than one branch"
  [ -z "$(own_git -C "$copy" status --porcelain)" ] || die "the copy is not as its commit"
}

# No `.git` but the copy's own ever reaches the bot, nor a repository that has another name: each has a
# history, and the address it came from, which can hold a password.
setup_refuses_a_folder_with_a_repository_in_it() {
  local mine="$at/mine" folder
  mkdir -p "$mine" "$at/empty" "$at/holds-one/deep" "$at/holds-bare/deep" "$at/holds-a-file"
  own_git -C "$mine" init -q
  echo TAKEN-OUT >"$mine/.env"
  own_git -C "$mine" add -A
  own_git -C "$mine" commit -q -m one
  own_git -C "$mine" rm -q .env
  own_git -C "$mine" commit -q -m two
  own_git clone -q --bare "$mine" "$at/bare"
  cp -a "$at/bare" "$at/holds-bare/deep/not-named-so"
  cp -a "$mine" "$at/holds-one/deep/"
  echo "gitdir: $mine/.git" >"$at/holds-a-file/.git"
  refused() {
    run setup --project "$1"
    is 1
    says "$2"
    [ ! -e "$test" ] || die "it made the folder"
  }
  for folder in "$at/bare" "$at/bare/objects" "$mine/.git"; do refused "$folder" "is git's own folder"; done
  refused "$at/holds-one" "$at/holds-one/deep/mine"
  refused "$at/holds-bare" "$at/holds-bare/deep/not-named-so"
  # The last commit of this one has no file.
  refused "$mine" "Nothing in $mine is in the last commit"
  own_git -C "$at/empty" init -q
  refused "$at/empty" "Nothing in $at/empty is in the last commit"
}

setup_makes_a_copy_that_stands_alone() {
  mkdir "$at/first"
  own_git -C "$at/first" init -q
  echo one >"$at/first/a.txt"
  own_git -C "$at/first" add -A
  own_git -C "$at/first" commit -q -m one
  # This one keeps no objects: it reads those of the first.
  own_git clone -q --shared "$at/first" "$at/mine"
  run setup --project "$at/mine"
  is 0
  mv "$at/first" "$at/gone"
  own_git -C "$test/bots/lia/project" fsck --full >/dev/null 2>&1 || die "the copy needs the original's objects"
}
# Setup in a copy of this repository where every program was built before, and today's build makes those
# of the packages that the real task names, as cargo has them. `mise` is made up, and $1 is one more
# program that it does not make. An older program that got through ran in every rehearsal of a day.
set_up_from_a_build() {
  local repo="$at/repo" name
  mkdir -p "$repo/scripts" "$repo/target/release" "$repo/apps/app/build"
  cp scripts/first-bot.sh scripts/first-bot-update.sh scripts/first-bot-updater.sh "$repo/scripts/"
  cp -R "$at/built/web" "$repo/apps/app/build/web"
  echo "an older page" >"$repo/apps/app/build/web/index.html"
  printf '#!/bin/bash\necho %q\n' "$at/built/engine-program/t3" >"$repo/scripts/fetch-t3.sh"
  for name in $(cd "$at/built/bin" && ls); do echo old >"$repo/target/release/$name"; done
  # shellcheck disable=SC2016 # It is JavaScript.
  cargo metadata --no-deps --locked --format-version 1 | "$node" -e '
    const task = /\[tasks\.first-bot-build\][^]*?"(cargo build [^"]*)"/.exec(require("fs").readFileSync("mise.toml", "utf8"))[1];
    const named = [...task.matchAll(/ -p (\S+)/g)].map(([, name]) => name);
    for (const { name, targets } of JSON.parse(require("fs").readFileSync(0, "utf8")).packages)
      for (const { kind, name: program } of targets)
        if (named.includes(name) && kind.includes("bin")) console.log(program);' | grep -vxF -- "$1" >"$at/orders/made"
  # shellcheck disable=SC2016 # They are for the made-up program.
  printf '#!/bin/bash\n[ "$*" = "run first-bot-build" ] || exit 1\nwhile read -r name; do echo new >"target/release/$name"; done <%q\n[ -e %q ] || { mkdir -p apps/app/build/web; echo "todays page" >apps/app/build/web/index.html; }\n' \
    "$at/orders/made" "$at/orders/makes-no-page" >"$at/path/mise"
  chmod 755 "$at/path/mise" "$repo/scripts/fetch-t3.sh"
  code=0
  said="$(as_owner FOLDBOTS_TEST_BUILT= "$repo/scripts/first-bot.sh" setup 2>&1 </dev/null)" || code=$?
  printf '$ setup (%s)\n%s\n' "$code" "$said"
}

setup_takes_the_programs_of_todays_build() {
  local name
  set_up_from_a_build none
  is 0
  for name in $(cd "$at/built/bin" && ls); do
    [ "$(cat "$test/v/1/bin/$name")" = new ] || die "$name is of an older build"
  done
}

setup_refuses_a_program_its_build_did_not_make() {
  set_up_from_a_build foldbots-server
  is 1
  says "The build made no foldbots-server"
  [ ! -e "$test/v/1/bin/foldbots-server" ] || die "it took the one of an older build"
}

setup_takes_the_page_of_todays_build() {
  set_up_from_a_build none
  is 0
  [ "$(cat "$test/v/1/web/index.html")" = "todays page" ] || die "the page is: $(cat "$test/v/1/web/index.html")"
}

setup_refuses_a_page_its_build_did_not_make() {
  touch "$at/orders/makes-no-page"
  set_up_from_a_build none
  is 1
  says "The build made no page"
  [ ! -e "$test/v/1/web" ] || die "it took the one of an older build"
}


# Flutter deletes the file that says its version when it sets itself up, and writes it at the end. mise takes one that was
# cut in between for installed, so nobody but the build puts it right.
setup_mends_a_flutter_whose_first_run_was_cut() {
  local sdk="$at/flutter" pinned
  pinned="$(sed -n 's/.*"flutter": *"\([^"]*\)".*/\1/p' "$root/.fvmrc")"
  mkdir -p "$sdk/bin/cache"
  printf '#!/bin/bash\n[ "$*" = --version ] || exit 1\n[ ! -e %q ] || { echo "no network" >&2; exit 1; }\necho ran >>%q\nprintf %q >%q\n' \
    "$at/orders/no-network" "$at/orders/flutter" "{ \"frameworkVersion\": \"$pinned\" }" "$sdk/bin/cache/flutter.version.json" >"$sdk/bin/flutter"
  chmod 755 "$sdk/bin/flutter"
  finds() {
    code=0
    said="$(env -i PATH="$sdk/bin:/usr/bin:/bin" HOME="$at" bash -c 'set -euo pipefail; source "$1"; command -v flutter' - "$root/apps/app/tool/flutter.sh" 2>&1)" || code=$?
  }
  touch "$at/orders/no-network"
  finds
  is 1
  says "no network"
  rm "$at/orders/no-network"
  finds
  is 0
  says "$sdk/bin/flutter"
  finds
  is 0
  [ "$(cat "$at/orders/flutter")" = ran ] || die "it sets up a Flutter that is whole"
}

setup_takes_no_program_but_claude_code() {
  local leads_to
  for leads_to in "/usr/bin/env A=1 claude" "$node /a/cli.js"; do
    printf '#!/bin/bash\nexec %s "$@"\n' "$leads_to" >"$at/path/system/claude"
    run setup
    is 1
    says "${leads_to%% *}"
    says "--claude"
    hides "Ready"
    [ -z "$(ls "$test/claude")" ] || die "it kept the wrong program"
    run start
    is 1
  done
  run setup --claude "$at/path/the-program"
  is 0
  cmp -s "$at/path/the-program" "$test/claude/claude" || die "it is not the program that was named"
  # A wrong one later does not take the place of the right one.
  run setup --claude /usr/bin/env
  is 1
  cmp -s "$at/path/the-program" "$test/claude/claude" || die "the wrong program took the place of the right one"
}

setup_refuses_a_project_that_holds_the_owners_files() {
  local folder why other="$at/other account"
  mkdir -p "$at/home/.claude/below" "$other/below" "$at/work/deep/er" "$at/linked"
  for folder in .ssh .t3 .config .gnupg; do
    mkdir -p "$at/home/$folder/below"
    for why in "$at/home/$folder" "$at/home/$folder/below"; do
      run setup --project "$why"
      is 1
      says "$why cannot be the project"
      says "it is in your ~/$folder"
    done
  done
  # The test folder is in none of these either.
  for folder in .claude .ssh .t3 .config .gnupg; do
    test="$at/home/$folder/test"
    run setup
    is 1
    says "$test cannot be the test folder"
    [ ! -e "$test" ] || die "it made the folder"
  done
  test="$at/test"
  # A login of another account is still a login, and so is what lies beside it.
  mv "$at/home/.claude/.credentials.json" "$other/"
  while IFS='|' read -r folder why; do
    run setup --login "$other" --project "$folder"
    is 1
    says "$folder cannot be the project: it is $why"
    [ ! -e "$test" ] || die "it made the folder"
  done <<END
$at/home|$at/home, or holds it
$at|$at/home, or holds it
/|$at/home, or holds it
$at/home/.claude|in Claude Code's own folder
$at/home/.claude/below|in Claude Code's own folder
$other|in the folder of the login
$other/below|in the folder of the login
END
  cp "$other/.credentials.json" "$at/work/deep/"
  ln -s "$other/.credentials.json" "$at/linked/.credentials.json"
  for folder in "$at/work" "$at/work/deep" "$at/work/deep/er" "$at/linked"; do
    run setup --login "$other" --project "$folder"
    is 1
    says "$folder cannot be the project: a Claude Code login is in it"
    [ ! -e "$test" ] || die "it made the folder"
  done
  mkdir -p "$test/below"
  for folder in "$test" "$test/below"; do
    run setup --login "$other" --project "$folder"
    is 1
  done
  rmdir "$test/below" "$test"
  mv "$other/.credentials.json" "$at/home/.claude/"
  mkdir "$at/plain"
  ln -s /etc/hostname "$at/plain/link"
  echo text >"$at/plain/file"
  echo KEY=private >"$at/plain/.env"
  echo .env >"$at/plain/.gitignore"
  run setup --project "$at/plain"
  is 0
  # In a folder that is in no repository nothing says what is private, so all of it comes, and it says so.
  [ -e "$test/bots/lia/project/.env" ] || die "a part of the folder is not there"
  says "Copied all of $at/plain"
  says "it is in no git repository, and none is in it"
  says ".env"
  [ -L "$test/bots/lia/project/link" ] || die "it followed a link"
  [ -d "$test/bots/lia/project/.git" ] || die "the copy is no repository"
}

setup_twice_keeps_what_the_bot_did() {
  run setup --name Nina
  is 0
  echo mine >"$test/bots/lia/project/hello.txt"
  run setup
  is 0
  says "Kept"
  says "Nina"
  [ "$(cat "$test/bots/lia/project/hello.txt")" = mine ] || die "the project was made again"
  grep -q '"name": "Nina"' "$test/v/$(cat "$test/current")/central.json" || die "the name was lost"
  run setup --project "$at/path"
  is 1
  says "clean"
  # The copy is the bot's, and the original may be gone by then.
  test="$at/t2"
  mkdir "$at/mine"
  echo one >"$at/mine/a.txt"
  run setup --project "$at/mine"
  is 0
  rm -r "$at/mine"
  run setup
  is 0
  says "Kept the bot's project"
  [ "$(cat "$test/bots/lia/project/a.txt")" = one ] || die "the copy is gone"
}

setup_refuses_answers_that_cannot_work() {
  run setup --model claude-3-opus
  is 1
  says "claude-opus-5-6"
  run setup --name ''
  is 1
  run setup --name "$(printf 'a\033[2Jb')"
  is 1
  run setup --wrong
  is 2
  chmod 644 "$at/home/.claude/.credentials.json"
  run setup
  is 1
  says "chmod 600"
  rm "$at/home/.claude/.credentials.json"
  run setup
  is 1
  says "sign in"
  [ ! -e "$test" ] || die "it made the folder"
}

setup_refuses_a_folder_others_can_change() {
  mkdir -m 777 "$at/open"
  chmod 777 "$at/open"
  test="$at/open/below/test"
  run setup
  is 1
  says "$at/open"
  [ ! -e "$at/open/below" ] || die "it made the folder"
  # The same for a folder further up that only its group can change.
  mkdir -m 700 "$at/open/below"
  chmod 770 "$at/open"
  run setup
  is 1
  says "$at/open"
  rmdir "$at/open/below"
  chmod 1777 "$at/open"
  test="$at/open/test"
  run setup
  is 0
}

a_folder_of_someone_else_is_left_alone() {
  mkdir -m 700 "$test"
  echo mine >"$test/file"
  local command
  for command in setup clean start; do
    run "$command" --yes
    is 1
    [ "$(cat "$test/file")" = mine ] || die "$command changed it"
  done
  # A mark that came with a copy of another test folder is not this folder's.
  test="$at/first"
  run setup
  is 0
  cp -a "$at/first" "$at/copy"
  test="$at/copy"
  run clean --yes
  is 1
  [ -e "$at/copy/v/1/node.json" ] || die "it deleted a copy"
  # Nor is a mark that is a link to one that says the right thing.
  test="$at/first"
  mv "$test/made-by-first-bot" "$at/mark"
  ln -s "$at/mark" "$test/made-by-first-bot"
  run clean --yes
  is 1
  [ -e "$test/v/1/node.json" ] || die "it took a link for its mark"
}

a_port_in_use_is_said_before_anything_starts() {
  run setup
  is 0
  local taken
  for taken in "$page" "$engine"; do
    "$node" -e 'require("net").createServer().listen(+process.argv[1], "127.0.0.1", () => console.log("up"))' "$taken" >"$at/up" &
    local holder=$!
    until [ -s "$at/up" ]; do sleep 0.05; done
    run start
    kill "$holder"
    wait "$holder" 2>/dev/null || true
    : >"$at/up"
    is 1
    says "$taken"
    [ -z "$(ls "$test/pids")" ] || die "something started"
  done
  # The owner's own T3 Code, whether it runs now or not: another program may have the port here.
  local own_page="$page"
  engine=3773
  run setup
  is 1
  says "your own T3 Code's"
  page=3773 engine="$own_page"
  run setup
  is 1
  says "your own T3 Code's"
}

stop_and_status_with_nothing_running() {
  run stop
  is 1
  says "setup"
  run setup
  is 0
  run stop
  is 0
  says "no process and no mount"
  run status
  is 0
  says "not running"
  run link
  is 1
  says "start"
  run restart-server
  is 1
}

status_shows_no_secret_and_nothing_that_drives_the_terminal() {
  run setup
  is 0
  local long=MadeUpValueOf24Letters00
  {
    echo "one sk-ant-oat01-$long."
    echo "two Bearer $long."
    echo "three http://127.0.0.1:1/pair#$long."
    echo "four http://127.0.0.1:1/?token=$long."
    printf 'five \033[2J \007 \177 \r \233 2J \302\233 2J \302\205 É after\n'
  } >"$test/logs/node.log"
  run status
  is 0
  local line
  for line in "one (cut)" "two Bearer (cut)" "three http://127.0.0.1:1/pair#(cut)" "four http://127.0.0.1:1/?token=(cut)"; do says "$line"; done
  hides "$long"
  says "É after"
  # What was cut from T3 Code's words is one line, with how many.
  printf '%s\n' kept "(cut)" "(cut)" "(cut)" >"$test/logs/engine.log"
  run status
  is 0
  says "    kept"
  says "    Lines cut, since they could hold a secret: 3"
  hides "    (cut)"
  iconv -f UTF-8 -t UTF-8 <<<"$said" >/dev/null || die "a byte that is no character came through"
  # The controls of 7 bits, and those of 8 bits as UTF-8 writes them.
  ! LC_ALL=C grep -qP '[\x00-\x08\x0b-\x1f\x7f]|\xc2[\x80-\x9f]' <<<"$said" || die "a control came through"
}

# A program that ends as one does on a busy computer, and slowly enough to see it: when it is told to, its
# environment goes at once, and another thread has its port for three seconds more, or for as many as it is given.
slow_to_end() {
  cc -pthread -x c -o "$1" - <<'END'
#include <arpa/inet.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <unistd.h>
static volatile int told;
static int more = 3;
static void *rest(void *none) {
  while (!told) usleep(10000);
  sleep(more);
  _exit(0);
}
int main(int count, char **given) {
  sigset_t term;
  pthread_t other;
  int door = socket(AF_INET, SOCK_STREAM, 0), one = 1, heard;
  struct sockaddr_in at = {.sin_family = AF_INET, .sin_port = htons(atoi(given[1])), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  if (count > 2) more = atoi(given[2]);
  setsockopt(door, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
  if (bind(door, (struct sockaddr *)&at, sizeof at) || listen(door, 16)) return 1;
  sigemptyset(&term);
  sigaddset(&term, SIGTERM);
  sigprocmask(SIG_BLOCK, &term, 0);
  pthread_create(&other, 0, rest, 0);
  sigwait(&term, &heard);
  told = 1;
  syscall(SYS_exit, 0);
}
END
}
has_a_door() { (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; }

stop_and_start_wait_for_what_still_has_a_port() {
  run setup
  is 0
  slow_to_end "$at/slow"
  local how slow
  for how in "a piece, stop" "no piece, stop" "a piece, restart-server" "a piece that ends by itself, start"; do
    run start
    is 0
    kill "$(cat "$test/pids/server")"
    no_door() { ! has_a_door "$page"; }
    until_true no_door
    (exec setsid env -i "FOLDBOTS_FIRST_BOT=$test" "$at/slow" "$page") &
    slow=$!
    until_true has_a_door "$page"
    if [ "$how" = "no piece, stop" ]; then rm "$test/pids/server"; else echo "$slow" >"$test/pids/server"; fi
    case "$how" in
      *stop)
        run stop
        is 0
        ! has_a_door "$page" || die "$how: it says that nothing is left, and the page's port is taken"
        ;;
      *restart-server)
        run restart-server
        is 0
        run stop
        is 0
        ;;
      *start)
        local others
        others="$(cat "$test/pids/engine" "$test/pids/node")"
        # shellcheck disable=SC2086 # PIDs, one per word.
        kill $others "$slow"
        no_piece() { [ -z "$(pieces)" ]; }
        until_true no_piece
        has_a_door "$page" || die "the case is another one"
        run start
        is 0
        run stop
        is 0
        ;;
    esac
    wait "$slow" 2>/dev/null || true
  done
}

stop_ends_no_process_of_someone_else() {
  run setup
  is 0
  # A number in the folder's notes that is another program's by now.
  sleep 300 &
  local stranger=$!
  echo "$stranger" >"$test/pids/node"
  run status
  is 0
  says "the node service: not running"
  run stop
  is 0
  runs "$stranger" || die "it ended a program that is not the test's"
  kill "$stranger"
  # One with an empty environment, which looks like a piece that ends. `stop` waits for it, and no more.
  env -i /usr/bin/sleep 300 &
  stranger=$!
  echo "$stranger" >"$test/pids/node"
  run stop
  is 0
  runs "$stranger" || die "it killed a program that is not the test's"
  kill "$stranger"
}

# What is another program's by now is not waited for: one that began after the number was written down, and one
# of another user. To wait takes 60 seconds here, and 45 for `start`, since each of the three has that number.
stop_and_start_do_not_wait_for_a_program_of_someone_else() {
  run setup
  is 0
  env -i /usr/bin/sleep 300 &
  local stranger=$! number command began
  # `start` ends right after it waited.
  mkdir -p "$test/engine-home/.local/bin"
  touch "$test/engine-home/.local/bin/claude"
  for number in "$stranger" 1; do
    for command in stop start; do
      tee "$test"/pids/{engine,node,server} <<<"$number" >/dev/null
      [ "$number" = 1 ] || touch -d "1 minute ago" "$test"/pids/{engine,node,server}
      began=$SECONDS
      run "$command"
      if [ "$command" = stop ]; then is 0; else is 1 && says "There are programs in"; fi
      [ $((SECONDS - began)) -lt 40 ] || die "$command waited for process $number"
    done
  done
  runs "$stranger" || die "it ended a program that is not the test's"
  kill "$stranger"
}

# What does not finish ending is said, each time, and `start` waits for it. What is dead already, and only its
# parent did not look yet, is not that.
stop_says_each_time_what_still_ends() {
  run setup
  is 0
  slow_to_end "$at/slow"
  # shellcheck disable=SC2016 # It is the other shell's.
  bash -c 'env -i "$1" /usr/bin/sleep 300 & echo $! >"$2"; exec sleep 300' _ "FOLDBOTS_FIRST_BOT=$test" "$at/dead" &
  local parent=$! slow
  until_true test -s "$at/dead"
  until_true is_a_piece "$(cat "$at/dead")"
  run stop
  is 0
  grep -q '^State:.Z' "/proc/$(cat "$at/dead")/status" || die "the case is another one"
  kill "$parent"
  (exec setsid env -i "FOLDBOTS_FIRST_BOT=$test" "$at/slow" "$page" 900) &
  slow=$!
  until_true has_a_door "$page"
  local _
  for _ in first second; do
    run stop
    is 1
    says "Still ending: process $slow"
    hides "Stopped:"
    has_a_door "$page" || die "the case is another one"
  done
  (sleep 5 && kill -KILL "$slow") &
  run start
  is 0
  wait "$slow" 2>/dev/null || true
  run stop
  is 0
}
is_a_piece() { grep -qzxF "FOLDBOTS_FIRST_BOT=$test" "/proc/$1/environ" 2>/dev/null; }

# Each piece is told to end before anything is killed, and then what a bot's session left. This waits
# as the script does, some 20 seconds.
stop_ends_all_of_a_session() {
  run setup
  is 0
  run start
  is 0
  local one session=()
  # The two parts of a session, by the home the launcher gives it. They outlive the engine. One is of a bot
  # made in the app.
  for one in session:bots/lia stubborn:app/bots/01kd/g1; do
    (exec setsid env -i HOME="$test/${one#*:}/state" "$node" "$root/scripts/first-bot-stand-in.mjs" "${one%:*}" "$at/orders") &
    session+=("$!")
  done
  until_true both_began
  run stop
  is 0
  says "no process and no mount"
  for one in "${session[@]}"; do ! runs "$one" || die "a part of the session still runs"; done
  [ "$(tr '\n' ' ' <"$at/orders/ended")" = "server engine node session " ] || die "told to end, in this order: $(tr '\n' ' ' <"$at/orders/ended")"
}

both_began() { grep -q session "$at/orders/session" 2>/dev/null && grep -q stubborn "$at/orders/session"; }

# A connection that drops while it works does not leave half of the test running.
stop_and_clean_finish_when_the_connection_drops() {
  run setup
  is 0
  touch "$at/orders/engine-ends-slowly"
  local command how one
  for command in stop "clean --yes"; do
    for how in terminal reader; do
      run start
      is 0
      rm -f "$at/orders/ended"
      if [ "$how" = terminal ]; then
        (as_owner script -qec "$script $command" /dev/null) </dev/null >/dev/null 2>&1 &
        one=$!
        until_true test -e "$at/orders/ended"
        kill -KILL "$one"
      else
        # shellcheck disable=SC2086 # The command and its flag.
        (as_owner "$script" $command) </dev/null 2>&1 | true &
        one=$!
      fi
      wait "$one" 2>/dev/null || true
      until_true no_script
      [ -z "$(pieces)" ] || die "$command, and no $how: something still runs"
      [ "$command" = stop ] || [ ! -e "$test" ] || die "$command, and no $how: the folder is still there"
      [ -e "$test" ] || run setup
    done
  done
}

# What cannot be ended is said, by `stop` and by a `start` that fails: here a mount that only another
# view of the disk has, where this user's commands do not reach it.
stop_and_start_say_what_is_left() {
  run setup
  is 0
  mkdir "$test/run/held"
  # What other cases unmount goes from this view too, or their mounts would stay in it.
  # shellcheck disable=SC2016 # It is the other shell's.
  unshare -Urm --propagation slave bash -c 'mount -t tmpfs none "$1" && echo up >"$2" && exec sleep 300' _ "$test/run/held" "$at/held" &
  local holder=$!
  until_true test -s "$at/held"
  run stop
  is 1
  says "Still mounted: $test/run/held"
  hides "Stopped:"
  echo no >"$at/orders/node-refuses"
  run start
  is 1
  says "Still mounted: $test/run/held"
  hides "What had started is stopped"
  kill "$holder"
  wait "$holder" 2>/dev/null || true
  run stop
  is 0
}

stop_unmounts_in_a_folder_with_a_space_in_its_name() {
  test="$at/a test"
  run setup
  is 0
  # A mount as the bot's walls make one, whose program is gone.
  mkdir "$test/run/mounted"
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const child = require("child_process").spawn("fusermount3", ["-o", "ro", "--", process.argv[1]], { stdio: ["ignore", "inherit", "inherit", "pipe"], env: { PATH: "/usr/bin:/bin", _FUSE_COMMFD: "3" } });
    child.on("exit", (code) => process.exit(code ?? 1))' "$test/run/mounted"
  # The kernel writes a space as \040.
  local kernels="$at/a\\040test/run/mounted"
  grep -qF -- " $kernels " /proc/self/mountinfo || die "the case made no mount"
  # Another program has a view of the disk of its own, with a copy of the mount in it, for a moment.
  unshare -Urm sleep 3 &
  local other=$!
  apart() { [ "$(readlink "/proc/$other/ns/mnt")" != "$(readlink /proc/self/ns/mnt)" ]; }
  until_true apart
  grep -qF -- " $kernels " "/proc/$other/mountinfo" || die "the case is another one"
  run stop
  if grep -qF -- " $kernels " /proc/self/mountinfo; then
    fusermount3 -uz -- "$test/run/mounted"
    die "the mount is still there"
  fi
  is 0
  says "no process and no mount"
}

start_gives_the_engine_nothing_of_the_owner() {
  run setup
  is 0
  run start
  is 0
  # The server, and the command that makes the session.
  local wanted tool
  wanted="$(printf '{"PATH":"%s","HOME":"%s","SHELL":"%s"}' "$test/v/1/engine-tools/bin" "$test/engine-home" "$test/v/1/engine-tools/shell")"
  [ "$(cat "$at/orders/engine-ran-with")" = "$wanted"$'\n'"$wanted" ] || die "it ran with something else: $(cat "$at/orders/engine-ran-with")"
  for tool in claude codex node npx; do [ ! -e "$test/v/1/engine-tools/bin/$tool" ] || die "$tool is within its reach"; done
  # What the node service may do there. The page's service has no session.
  [ "$(cat "$at/orders/rights")" = "orchestration:read orchestration:operate providers:manage" ] ||
    die "the services have other rights: $(cat "$at/orders/rights")"
  ! grep -qE '^[[:space:]]*$' "$test/logs/engine.log" || die "an empty line is in the log"
  # Its words are kept, but for those that speak of a secret.
  grep -q 'Listening on' "$test/logs/engine.log" || die "its words are not in the log"
  ! grep -qF MADE-UP- "$test/logs/engine.log" || die "a secret is in the log"
  ! LC_ALL=C grep -qP '\xe2\x96[\x80-\x9f]' "$test/logs/engine.log" || die "the picture of the link is in the log"
  # It is told to ask no login shell for a search path: the owner's answers with the owner's.
  [ "$(cat "$at/orders/told")" = '{"flag":"web","mode":"desktop","shellEnvironmentPrepared":true,"desktopBootstrapToken":""}' ] ||
    die "it is told something else: $(cat "$at/orders/told")"
  local piece
  for piece in engine node server; do
    ! grep -qaF -e OWNERS_OWN -e ANTHROPIC_BASE_URL "/proc/$(pid "$piece")/environ" || die "$piece has the owner's environment"
  done
  # It lists itself below its home, and a command looks for it there. Neither may be the owner's.
  [ "$(sort -u "$at/orders/server-home")" = "pair $test/v/1/central"$'\n'"serve $test/v/1/central" ] ||
    die "the page's service has another home: $(cat "$at/orders/server-home")"
  run stop
  is 0
}

start_refuses_a_program_where_the_engine_looks() {
  run setup
  is 0
  [ ! -e "$test/engine-home/.local" ] || die "setup made the folder"
  mkdir -p "$test/engine-home/.local/bin"
  cp /usr/bin/true "$test/engine-home/.local/bin/claude"
  run start
  is 1
  says "$test/engine-home/.local/bin"
  [ ! -e "$at/orders/engine-ran-with" ] || die "the engine was started"
}

# However `start` is cut short, what it had started ends, though nobody is there to read what it says.
start_cut_short_leaves_nothing() {
  run setup
  is 0
  local how one
  # Less than the minute after which `start` gives up by itself on a node that says nothing: a `start`
  # that is deaf to the end of its terminal would pass for one that heard it.
  patience=45
  for how in "the terminal went away" "TERM" "HUP" "nobody reads on"; do
    touch "$at/orders/node-is-slow"
    rm -f "$at/orders/node-began"
    case "$how" in
      "the terminal went away")
        # An SSH connection that drops: the terminal is gone, and every word to it fails.
        (as_owner script -qec "$script start" /dev/null) </dev/null >/dev/null 2>&1 &
        one=$!
        until_true test -e "$at/orders/node-began"
        [ -n "$(pieces)" ] || die "nothing runs yet"
        kill -KILL "$one"
        ;;
      TERM | HUP)
        (as_owner "$script" start) </dev/null >"$at/said" 2>&1 &
        one=$!
        until_true test -e "$at/orders/node-began"
        kill "-$how" "$one"
        ;;
      "nobody reads on")
        rm "$at/orders/node-is-slow"
        (as_owner "$script" start) </dev/null 2>&1 | head -n 1 &
        one=$!
        ;;
    esac
    wait "$one" 2>/dev/null || true
    until_true no_script
    [ -z "$(pieces)" ] || die "$how, and this still runs: $(ps -o pid=,args= -p "$(pieces | paste -sd,)")"
    case "$how" in TERM | HUP)
      grep -q 'Start did not finish. What had started is stopped' "$at/said" || die "$how, and it does not say what it did: $(cat "$at/said")"
      ;;
    esac
  done
  patience=300
  # An error that nothing in it looks for: here the log of the node cannot be put aside.
  rm -f "$test/logs/node.log.before"
  mkdir -p "$test/logs/node.log.before/in-the-way"
  : >"$test/logs/node.log"
  run start
  is 1
  says "Start did not finish. What had started is stopped"
  [ -z "$(pieces)" ] || die "it failed, and a piece still runs"
  rm -r "$test/logs/node.log.before"
  run start
  is 0
  run stop
  is 0
}

# With a part gone, `start` and `link` must not each send the owner to the other.
start_and_link_say_which_part_is_gone() {
  run setup
  is 0
  run start
  is 0
  local gone command
  gone="$(pid server)"
  kill -KILL "$gone"
  until_true no_mark "$gone"
  for command in start link restart-server; do
    run "$command"
    is 1
    says "Running: T3 Code, the node service."
    says "Not running: the page's service."
    says "first-bot.sh stop"
  done
  run stop
  is 0
  run start
  is 0
  run stop
  is 0
}
no_mark() { ! grep -qzF FOLDBOTS_FIRST_BOT= "/proc/$1/environ" 2>/dev/null; }

start_link_restart_stop() {
  run setup
  is 0
  run start
  is 0
  local link of_node of_server of_engine
  link="$(tail -n 1 <<<"$said")"
  [[ "$link" =~ ^ready:\ http://127\.0\.0\.1:$page/pair#[A-Za-z0-9_-]{22}$ ]] || die "the last line is no link"
  hides MADE-UP-
  of_engine="$(pid engine)" of_node="$(pid node)" of_server="$(pid server)"
  # Each has a session of its own, so the end of the terminal that started it does not reach it.
  local one
  for one in "$of_engine" "$of_node" "$of_server"; do
    runs "$one" || die "a piece is gone"
    [ "$(ps -o sid= -p "$one" | tr -d ' ')" = "$one" ] || die "a piece hangs on the terminal"
  done
  [ "$(mode "$test/keys/engine-node")" = 600 ] || die "the session is open"
  [ "$(wc -l <"$test/keys/engine-node")" = 1 ] || die "the session is not one line"
  # Two starts are one.
  run start
  is 1
  says "first-bot.sh link"
  says "first-bot.sh stop"
  run link
  is 0
  local other
  other="$(tail -n 1 <<<"$said")"
  [ "$other" != "$link" ] || die "the same link again"
  run restart-server
  is 0
  [ "$(pid engine) $(pid node)" = "$of_engine $of_node" ] || die "more than the server started again"
  [ "$(pid server)" != "$of_server" ] || die "the server did not start again"
  ! runs "$of_server" || die "the old server still runs"
  run status
  is 0
  hides MADE-UP-
  hides MadeUpCode
  # No secret is in a file but the one session, which the node service alone is told of, nor on a command line.
  local found
  found="$(grep -rlE 'MADE-UP-|MadeUpCode' "$test" | sort | tr '\n' ' ')"
  [ "$found" = "$test/keys/engine-node " ] || die "a secret is in: $found"
  # The words come on standard input, or the grep would find itself.
  # shellcheck disable=SC2062 # The paths are files to read, not the pattern.
  found="$(printf '%s\n' "$(cat "$at/orders/session")" "$(cat "$at/orders/pairing")" "$(cat "$at/orders/code")" | grep -laF -f - /proc/[0-9]*/cmdline 2>/dev/null || true)"
  [ -z "$found" ] || die "a secret is on a command line: $found"
  # Another program that names the folder is not the test's to end.
  (cd "$test" && exec env PWD="$test" sleep 300) &
  local mine=$!
  run stop
  is 0
  says "no process and no mount"
  for one in "$of_engine" "$of_node" "$(pgrep -f "$test/v/1/central.json" || echo 0)"; do
    [ "$one" = 0 ] || ! runs "$one" || die "a piece still runs"
  done
  runs "$mine" || die "it ended a program that is not the test's"
  kill "$mine"
}

a_piece_that_does_not_start_is_named_and_the_rest_stopped() {
  run setup
  is 0
  echo 'the hard core limit is 0 here, and a crash would hand the token out. Raise it: LimitCORE=1' >"$at/orders/node-refuses"
  run start
  is 1
  says "node service"
  says "$(cat "$at/orders/node-refuses")"
  says "It ended by itself"
  hides MADE-UP-
  [ -z "$(naming "$test/v/1/engine")" ] || die "the engine still runs"
  # The same when what it says of it reaches nobody.
  (as_owner "$script" start) </dev/null >/dev/null 2>/dev/full || true
  [ -z "$(naming "$test/v/1/engine")" ] || die "the engine still runs, since the words had nowhere to go"
}

a_piece_that_dies_once_it_is_ready_is_named() {
  run setup
  is 0
  touch "$at/orders/node-dies"
  run start
  is 1
  says "Did not start: the node service. It ended right after it was ready."
  hides "ready: http"
  [ -z "$(pieces)" ] || die "a piece still runs"
}

a_link_that_is_not_made_stops_everything() {
  run setup
  is 0
  touch "$at/orders/no-link"
  run start
  is 1
  says "It runs, and made no link."
  [ -z "$(pieces)" ] || die "a piece still runs"
}

an_engine_that_fails_is_heard() {
  run setup
  is 0
  touch "$at/orders/engine-fails"
  run start
  is 1
  says "Did not start: T3 Code. It ended by itself."
  says "    Error: no space left on device"
  says "at open (t3.mjs:1:1)"
  hides MADE-UP-
  hides "[31m"
}

# What T3 Code leaves of provider $1, as the real one writes it: installed or not, its version, its status and
# its message, each as JSON.
leaves() {
  cat >"$at/orders/leaves-$1" <<END
{
  "displayName": "MADE-UP-name",
  "installed": $2,
  "version": $3,
  "status": $4,
  "auth": {
    "status": "unknown",
    "email": "MADE-UP-owner@example.invalid"
  },
  "checkedAt": "2026-12-24T10:00:00.000Z",
  "message": $5,
  "versionAdvisory": {
    "status": "MADE-UP-advice",
    "message": null
  }
}
END
}

# The start that follows stops, says why, and keeps the same words. Nothing of an account is in either.
stops_for_the_provider() {
  run start
  is 1
  says "The bot did not start"
  hides MADE-UP-
  [ -z "$(naming "$test/v/1/engine")" ] || die "the engine still runs"
  [ -e "$test/update/outside" ] || die "the updater would start it again"
  [ "$(mode "$test/logs/found.log")" = 600 ] || die "others can read the reason"
  grep -qF "$(grep -F "    claudeAgent: " <<<"$said")" "$test/logs/found.log" || die "the reason was not kept"
  ! grep -qF MADE-UP- "$test/logs/found.log" || die "it kept what may name an account"
}

an_engine_that_finds_a_program_of_the_owner_is_stopped() {
  run setup
  is 0
  touch "$at/orders/finds-claudeAgent"
  stops_for_the_provider
  says "outside the bot's walls"
  says "does not prevent"
  says "    claudeAgent: installed=true status=ready version=2.1.355 checkedAt=2026-12-24T10:00:00.000Z message=(none)"
  says "    codex: installed=false status=error version=null"
  hides "did not get an answer in time"
}

# T3 Code writes `installed` also for a program that it had no answer about.
an_engine_that_had_no_answer_in_time_is_stopped_and_says_so() {
  run setup
  is 0
  leaves claudeAgent true null '"error"' '"Claude Agent CLI is installed but failed to run. Timed out while running command."'
  stops_for_the_provider
  says "did not get an answer in time"
  says "message=Claude Agent CLI is installed but failed to run. Timed out while running command."
  hides "It found a Claude Code"
  leaves codex true null '"error"' '"Timed out while checking Codex app-server provider status."'
  stops_for_the_provider
  says "message=Timed out while checking Codex app-server provider status."
  # One that was found beside one that did not answer is found.
  leaves codex true '"0.99.0"' '"ready"' '"MADE-UP-words"'
  stops_for_the_provider
  says "It found a Claude Code or a Codex"
  hides "did not get an answer in time"
}

# A message can quote what a program wrote: only the sentences that are known are shown.
an_engine_with_words_of_an_account_shows_none() {
  run setup
  is 0
  leaves claudeAgent true '"2.1.355 MADE-UP-version"' '"MADE-UP-status"' \
    '"Codex app-server provider probe failed: Codex App Server process exited with code 1: \"MADE-UP-person\" at /home/MADE-UP-owner."'
  stops_for_the_provider
  says "message=Codex app-server provider probe failed: Codex App Server process exited with code 1 (the rest is cut"
  says "version=(cut) "
  says "status=(cut) "
}

# The sentence of the real one for a Codex that is not there is T3 Code's own: nothing of it is cut. And one that
# was found is found, whatever is said of the other.
an_engine_that_found_one_says_so_whatever_it_says_of_the_other() {
  # shellcheck disable=SC2016 # The backticks are its own.
  local none='Could not start Codex CLI (`codex`). Check Settings → Providers → Codex → Binary path on the server. Installing ChatGPT or Codex desktop may not add codex to PATH.'
  run setup
  is 0
  touch "$at/orders/finds-claudeAgent"
  leaves codex false null '"error"' "\"$none\""
  stops_for_the_provider
  says "It found a Claude Code or a Codex"
  says "message=$none"
  hides "the rest is cut"
  echo MADE-UP-words >"$at/orders/leaves-codex"
  stops_for_the_provider
  says "It found a Claude Code or a Codex"
  hides "did not say clearly"
}

# Only a clear "not installed" lets the start go on.
an_engine_that_does_not_say_clearly_is_stopped() {
  local odd
  run setup
  is 0
  for odd in 'MADE-UP-words' '{' '[]' $'{\n  "installed": "false"\n}' $'{\n  "status": "error"\n}' \
    $'{\n  "auth": {\n    "installed": false\n  }\n}' $'{\n  "installed": false,\n  "installed": null\n}' \
    $'{\n  "installed": false,'; do
    printf '%s\n' "$odd" >"$at/orders/leaves-claudeAgent"
    stops_for_the_provider
    says "did not say clearly"
  done
  # Both at once is found.
  printf '{\n  "installed": false,\n  "installed": true\n}\n' >"$at/orders/leaves-claudeAgent"
  stops_for_the_provider
  says "It found a Claude Code or a Codex"
  leaves claudeAgent false null '"warning"' '"Claude provider status has not been checked in this session yet."'
  stops_for_the_provider
  says "did not say clearly"
  rm "$at/orders/leaves-claudeAgent"
  touch "$at/orders/locks-claudeAgent"
  stops_for_the_provider
  says "did not say clearly"
  says "    claudeAgent: (its file cannot be read)"
  rm "$at/orders/locks-claudeAgent"
  run start
  is 0
  [ ! -e "$test/update/outside" ] || die "the updater would not start it again"
  run stop
  is 0
}

clean_asks_and_deletes_only_its_own() {
  run setup
  is 0
  run start
  is 0
  run clean
  is 1
  says "--yes"
  [ -e "$test/v/1/node.json" ] || die "it deleted without a yes"
  mkdir "$at/outside"
  echo mine >"$at/outside/file"
  ln -s "$at/outside" "$test/bots/lia/project/way-out"
  mkdir -m 000 "$test/bots/lia/state/closed"
  mkdir -p "$at/home/FoldBots/texts"
  echo mine >"$at/home/FoldBots/texts/letter"
  run clean --yes
  is 0
  says "$at/home/FoldBots"
  [ "$(cat "$at/home/FoldBots/texts/letter")" = mine ] || die "it deleted what a bot made in the app did"
  [ ! -e "$test" ] || die "it is still there"
  [ "$(cat "$at/outside/file")" = mine ] || die "it followed a link"
  run clean --yes
  is 1
}

# --- Versions: update and back ----------------------------------------------------------------------

# A made-up repository where every commit is a version, and a checkout of its first one, which the case
# types in. The script of each says which it is of, and so does each program and the page. `mise` is made
# up too: it "builds" what the commit says.
versions() {
  local tree="$at/tree"
  mkdir -p "$tree/scripts" "$tree/apps/web"
  own_git -C "$tree" init -q
  printf '%s\n' build target .cache >"$tree/.gitignore"
  cp scripts/first-bot-update.sh scripts/first-bot-updater.sh "$tree/scripts/"
  # shellcheck disable=SC2016 # It is the other script's.
  printf '#!/bin/bash\ncd "$(dirname "$0")/.."\nmkdir -p .cache/engine\nprintf "#!/bin/bash\\nexec %%q %%q engine@%%s %%q \\"\\$@\\"\\n" %q %q "$(cat tag)" %q >.cache/engine/t3\nchmod 755 .cache/engine/t3\necho "$PWD/.cache/engine/t3"\n' \
    "$node" "$root/scripts/first-bot-stand-in.mjs" "$at/orders" >"$tree/scripts/fetch-t3.sh"
  chmod 755 "$tree/scripts/fetch-t3.sh"
  cat >"$at/path/mise" <<MISE
#!/bin/bash
node=$(printf %q "$node") stand_in=$(printf %q "$root/scripts/first-bot-stand-in.mjs") orders=$(printf %q "$at/orders")
MISE
  cat >>"$at/path/mise" <<'MISE'
[ "$*" != --version ] || { echo "9.9.9 made up"; exit; }
[ "$*" = "run first-bot-build" ] || exit 1
# What each process of an update's build has in its environment, from this one up.
at=$$
while grep -qazE '^FOLDBOTS_UPDATER?=' "/proc/$at/environ"; do
  tr '\0' '\n' <"/proc/$at/environ" >>"$orders/build-environment"
  at="$(sed -n 's/^PPid:\t//p' "/proc/$at/status")"
done
touch "$orders/build-began"
while [ -e "$orders/build-waits" ]; do sleep 0.05; done
mkdir -p "${CARGO_TARGET_DIR:-target}"
[ ! -e "$orders/build-fails" ] || { echo "error: made up: it does not compile: /home/planted/main.rs"; exit 1; }
out="${CARGO_TARGET_DIR:-target}/release" tag="$(cat tag)"
mkdir -p "$out" apps/app/build/web .cache/fallback-fonts
echo "the page of $tag" >apps/app/build/web/index.html
for name in foldbots-launch foldbots-gitfilter jail-entry; do cp /usr/bin/true "$out/$name"; done
for role in node server; do
  printf '#!/bin/bash\nexec %q %q %q %q "$@"\n' "$node" "$stand_in" "$role@$tag" "$orders" >"$out/foldbots-$role"
  chmod 755 "$out/foldbots-$role"
done
MISE
  chmod 755 "$at/path/mise"
  [ -z "$first_changes" ] || printf '%s' "$first_changes" >"$tree/apps/web/changes.pt-BR.json"
  publish 1
  own_git clone -q "$at/published" "$at/checkout"
  script="$at/checkout/scripts/first-bot.sh" built=
}

# Commits version $1 and publishes it.
publish() {
  local tree="$at/tree"
  echo "$1" >"$tree/tag"
  sed "3i echo 'by the script of $1' >&2" "$root/scripts/first-bot.sh" >"$tree/scripts/first-bot.sh"
  chmod 755 "$tree/scripts/first-bot.sh"
  own_git -C "$tree" add -A
  own_git -C "$tree" commit -q -m "version $1"
  [ -e "$at/published" ] || own_git init -q --bare "$at/published"
  own_git -C "$tree" push -q -f "$at/published" HEAD:main
}

# A test of version 1 that runs, with a conversation and two devices in it.
talked() {
  versions
  run setup
  is 0
  run start
  is 0
  echo "a message of the owner" >"$test/v/1/central/said"
  printf 'laptop\nphone\n' >"$test/v/1/central/devices"
  echo "a thread" >"$test/v/1/engine/thread"
  echo mine >"$test/bots/lia/project/hello.txt"
}

# What the page's service answers: its version, what was said and which devices are in.
page_says() { [ "$(curl -s -m 5 --noproxy '*' "http://127.0.0.1:$page/")" = "$1" ] || die "the page says: $(curl -s -m 5 --noproxy '*' "http://127.0.0.1:$page/"), and not $1"; }
all_of_it='"said":["a message of the owner"],"devices":["laptop","phone"]}'
# Every file of folder $1, with its bytes and its times, and every folder. A socket is of what runs now,
# and `closed` is the last word of a service that ends.
whole() { (cd "$1" && find . -type d -printf '%p %m\n' -o ! -type s ! -name closed -printf '%p %y %m %s %T@\n' | sort && find . -type f ! -name closed -exec sha256sum {} + | sort); }
number() { cat "$test/current"; }
pids() { cat "$test"/pids/{engine,node,server}; }
all_run() { local one; for one in $(pids); do runs "$one" || die "a piece does not run"; done; }
# The end of the power: every process of the case, at once.
all_gone() {
  local left
  while left="$(pieces; naming "FOLDBOTS_TEST=$test")"; [ -n "$left" ]; do
    # shellcheck disable=SC2086 # PIDs, one per word.
    kill -KILL $left 2>/dev/null || true
    sleep 0.05
  done
}

# The script as a person at a terminal runs it. What it shows goes to $at/shown, and what goes to descriptor 4
# is typed. `answered` waits for its question, types $1, and gives what it said and how it ended.
at_a_terminal() {
  rm -f "$at/keys" "$at/shown"
  mkfifo "$at/keys"
  exec 4<>"$at/keys"
  (as_owner script -qefc "$script $*" /dev/null) <&4 >"$at/shown" 2>&1 &
  terminal=$!
  until_true grep -q "Type yes:" "$at/shown"
}
answered() {
  echo "$1" >&4
  code=0
  wait "$terminal" || code=$?
  said="$(cat "$at/shown")"
  printf '(typed %s: %s)\n%s\n' "$1" "$code" "$said"
}

update_changes_the_version_and_keeps_the_conversation() {
  talked
  local before after
  # Where the page's service says that it runs. The new one is not at that place.
  mkdir "$test/v/1/central/.local"
  before="$(whole "$test/v/1")"
  run update --yes
  is 0
  says "You have the newest version"
  publish 2
  run update
  is 1
  says "--yes"
  [ "$(number)" = 1 ] || die "it changed the version without a yes"
  page_says "{\"version\":\"1\",$all_of_it"
  run update --yes
  is 0
  says "Updated: version 2"
  hides MADE-UP-
  [ "$(number)" = 2 ] || die "the version is $(number)"
  all_run
  page_says "{\"version\":\"2\",$all_of_it"
  [ "$(cat "$test/v/2/web/index.html")" = "the page of 2" ] || die "the page is not the new one"
  [ "$(cat "$test/v/2/engine/thread")" = "a thread" ] || die "the engine's data did not come"
  [ ! -e "$test/v/2/central/.local" ] || die "the new version says that it runs where the old one did"
  [ "$(cat "$test/v/2/central/closed")" = 1 ] || die "the data were copied before the old service had ended"
  [ "$(cat "$test/bots/lia/project/hello.txt")" = mine ] || die "the bot's work is not there"
  # The new programs opened their own data and never the old: the old is as it was, to the byte and the time.
  [ "$(sort -u "$test/v/2/central/opened" | tr '\n' ' ')" = "1 2 " ] || die "the new store was not opened by the new program"
  after="$(whole "$test/v/1")"
  [ "$before" = "$after" ] || die "the old version changed: $(diff <(echo "$before") <(echo "$after"))"
  hides "The bot is at work"
  # The third leaves the first for a while: see updater_deletes_old_versions_later. A bot that works now stops, and it says so.
  publish 3
  (exec setsid env -i HOME="$test/bots/lia/state" "$node" "$root/scripts/first-bot-stand-in.mjs" session "$at/orders") &
  local bot=$!
  until_true grep -qx session "$at/orders/session"
  # What an earlier build left in the clone is in no later one.
  touch "$test/update/source/left"
  run update --yes
  is 0
  [ ! -e "$test/update/source/left" ] || die "it built with a file that is in no commit"
  says "The bot is at work"
  ! runs "$bot" || die "the bot of the old version still works"
  [ "$(cd "$test/v" && echo *)" = "1 2 3" ] || die "these versions are there: $(ls "$test/v")"
  page_says "{\"version\":\"3\",$all_of_it"
  run stop
  is 0
}

# The page's service of an older version had a session of its own, and each start made one more. The new one takes
# back all of them, and nobody else's, and the file goes. An older one that comes back makes its own again.
update_takes_back_the_session_of_the_pages_service() {
  talked
  ! grep -q '"session"' "$test/v/1/central.json" || die "the page's service is told of a session"
  local rights='"orchestration:read", "orchestration:operate"' key="$test/keys/engine-central"
  a_session() { printf '{ "sessionId": "%s", "method": "bearer-access-token", "scopes": [%s], "subject": "%s", "client": { "deviceType": "bot" }, "lastConnectedAt": null }' "$@"; }
  printf '[\n%s,\n%s,\n%s,\n%s,\n%s\n]\n' "$(a_session a1 "$rights" cli-issued-session)" \
    "$(a_session b2 "$rights, \"settings:write\", \"providers:manage\"" cli-issued-session)" \
    "$(a_session c3 "$rights" a-phone-of-the-owner)" "$(a_session d4 '"orchestration:read"' cli-issued-session)" \
    "$(a_session e5 "$rights" cli-issued-session)" >"$at/orders/sessions"
  echo MADE-UP-old >"$key"
  publish 2
  # T3 Code does not do it: the new version runs all the same, says so, and does it at its next start.
  touch "$at/orders/keeps-sessions-2"
  run update --yes
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  [ -e "$key" ] || die "nothing is left to say that it is still to do"
  run stop
  is 0
  run start
  is 0
  says "could not be taken back"
  rm "$at/orders/keeps-sessions-2"
  run stop
  is 0
  run start
  is 0
  hides "could not be taken back"
  [ "$(tr '\n' ' ' <"$at/orders/taken-back")" = "2 a1 2 e5 " ] || die "taken back: $(cat "$at/orders/taken-back")"
  [ ! -e "$key" ] || die "the key is still there"
  page_says "{\"version\":\"2\",$all_of_it"
  # With no such key nothing is asked.
  run stop
  is 0
  run start
  is 0
  [ "$(wc -l <"$at/orders/taken-back")" = 2 ] || die "it asked again"
  run stop
  is 0
}

# A version from before gave the node service one right more. An update makes a session without it, and the one from
# before makes its own again when it comes back.
update_gives_the_node_service_fewer_rights_and_back_what_it_had() {
  talked
  local fewer="orchestration:read orchestration:operate providers:manage"
  local more="${fewer/providers/settings:write providers}"
  sed -i "s/session engine-node $fewer/session engine-node $more/" "$test/v/1/first-bot.sh"
  rights_are() { [ "$(tail -n 1 "$at/orders/rights")" = "$1" ] || die "the rights are: $(cat "$at/orders/rights")"; }
  publish 2
  run update --yes
  is 0
  rights_are "$fewer"
  page_says "{\"version\":\"2\",$all_of_it"
  run back --yes
  is 0
  rights_are "$more"
  page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
  run update --yes
  is 0
  rights_are "$fewer"
  run stop
  is 0
}

# Version $1 as it was made before the app made bots.
as_before_the_app() {
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e 'const fs = require("fs"), file = process.argv[1], { app, ...rest } = JSON.parse(fs.readFileSync(file)); fs.writeFileSync(file, JSON.stringify(rest))' "$1/node.json"
  rm -rf "$test/app" "$test/never" "$test/found" "$test/sure"
}

update_lets_the_app_make_bots_in_a_test_from_before() {
  # shellcheck disable=SC2016 # It is the shell's.
  echo 'PATH="$HOME/flutter/bin:$PATH"' >"$at/home/.bashrc"
  talked
  as_before_the_app "$test/v/1"
  publish 2
  run update --yes
  is 0
  takes_bots 2 || die "the app still makes no bots"
  forbids 2 "$at/home/flutter/bin" || die "it did not ask the shell"
  forbids 2 "$test" || die "a bot made in the app may have the test folder"
  page_says "{\"version\":\"2\",$all_of_it"
  [ "$(cat "$test/bots/lia/project/hello.txt")" = mine ] || die "the bot's work is not there"
  # What is of a bot made in the app is of every version, and an update says that one is at work.
  mkdir -p "$test/app/bots/01kd/g1/state"
  echo mine >"$test/app/bots/01kd/g1/state/kept"
  (exec setsid env -i HOME="$test/app/bots/01kd/g1/state" "$node" "$root/scripts/first-bot-stand-in.mjs" session "$at/orders") &
  until_true grep -qx session "$at/orders/session"
  publish 3
  run update --yes
  is 0
  says "The bot is at work"
  [ "$(cat "$test/app/bots/01kd/g1/state/kept")" = mine ] || die "what is of a bot made in the app is gone"
  run stop
  is 0
}

# The updater has nothing of the owner's environment, and the version it makes knows their programs all the same.
updater_lets_the_app_make_bots_in_a_test_from_before() {
  # shellcheck disable=SC2016 # It is the shell's.
  echo 'PATH="$HOME/flutter/bin:$PATH"' >"$at/home/.bashrc"
  talked
  as_before_the_app "$test/v/1"
  publish 2
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  takes_bots 2 || die "the app still makes no bots"
  forbids 2 "$at/home/flutter/bin" || die "it did not ask the shell"
  # The script of the version before is in it, and `back` runs that one.
  forbids 2 "$test" || die "a bot made in the app may have an old version"
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# One shell says something and another nothing: what the silent one knows is what nobody would hear of.
update_makes_no_bots_in_the_app_where_one_shell_is_silent() {
  talked
  as_before_the_app "$test/v/1"
  # shellcheck disable=SC2016 # They are the startup files' own words.
  {
    printf 'PATH="$HOME/flutter/bin:$PATH"\nexec true\n' >"$at/home/.bashrc"
    printf 'PATH="$HOME/miniconda3/bin:$PATH"\n' >"$at/home/.bash_profile"
  }
  publish 2
  # The app asks for it: nobody types it in a terminal, which would know.
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  ! takes_bots 2 || die "a bot may have flutter/bin, and nobody was told"
  run status
  says "makes no bots in the app"
  says "bash"
  # Where it is known what a terminal knows, a shell that is silent is only told of.
  run stop
  is 0
  own_git -C "$at/checkout" pull -q
  run setup
  is 0
  takes_bots 3 || die "setup did not cure it"
  says "bash did not say"
  run start
  is 0
  publish 4
  looks 3
  asks 4 start "$(newest)"
  answers 4 taken
  rests
  must_tell last_result updated
  takes_bots 4 || die "the app makes no bots any more"
  publish 5
  run update --yes
  is 0
  says "bash did not say"
  run status
  says "bash did not say"
  run stop
  is 0
}

# The first is what the page tells the owner of such a test to type. The script there hands over to the one of
# the version that runs, which knows nothing of all this.
update_keeps_the_bots_out_of_the_folder_it_is_typed_in() {
  versions
  # What runs is from before the app, and so is its script.
  old_script() { sed -i 's/^start() {$/start() { : from before;/; s/note_typed/true/g; s/^is_typed() .*/is_typed() { false; }/' "$1"; }
  mkdir "$at/home/code"
  mv "$at/checkout" "$at/home/code/t3-bots"
  script="$at/home/code/t3-bots/scripts/first-bot.sh"
  run setup
  is 0
  as_before_the_app "$test/v/1"
  old_script "$test/v/1/first-bot.sh"
  cd "$at"
  run start
  is 0
  as_before_the_app "$test/v/1"
  publish 2
  own_git -C "$at/home/code/t3-bots" pull -q
  run update --yes
  is 0
  forbids 2 "$at/home/code/t3-bots" || die "a bot may write what the owner runs"
  run stop
  is 0
}

# From before the app, with an old script typed too: only where it was typed says which folder that is.
update_with_an_old_script_knows_the_folder_it_is_typed_in_or_makes_no_bots() {
  local typed
  versions
  mkdir "$at/home/code"
  mv "$at/checkout" "$at/home/code/t3-bots"
  script="$at/home/code/t3-bots/scripts/first-bot.sh"
  run setup
  is 0
  publish 2
  for typed in "$at/home/code/t3-bots" "$at"; do
    as_before_the_app "$test/v/$(number)"
    cd "$typed"
    run start
    is 0
    # As the scripts from before left it.
    rm -rf "$test/app" "$test/never" "$test/found" "$test/sure"
    looks "$(($(number) * 2))"
    asks "$(($(number) * 2 + 1))" start "$(newest)"
    rests_updated() { tells last_result updated && tells phase idle && [ "$(told_of running_commit)" = "$(newest)" ]; }
    until_true rests_updated
    if [ "$typed" = "$at" ]; then
      ! takes_bots 3 || die "a bot may write what the owner runs, and nobody was told"
      run status
      says "makes no bots in the app"
    else
      forbids 2 "$at/home/code/t3-bots" || die "a bot may write what the owner runs"
    fi
    run stop
    is 0
    [ "$typed" = "$at" ] || publish 3
  done
}

# With no shell that answers and nothing known from before, it cannot say which folders hold programs.
update_makes_no_bots_in_the_app_where_no_shell_answers() {
  talked
  as_before_the_app "$test/v/1"
  echo 'exit 1' | tee "$at/home/.bashrc" >"$at/home/.bash_profile"
  # Whoever runs this may have another shell than bash.
  echo 'exit 1' | tee "$at/home/.zshrc" "$at/home/.zprofile" >"$at/home/.profile"
  publish 2
  # The app asks for it: a terminal that it was typed in would know.
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  ! takes_bots 2 || die "a bot may have a folder of programs, and nobody knows which"
  page_says "{\"version\":\"2\",$all_of_it"
  run status
  says "makes no bots in the app"
  # The terminal knows.
  run stop
  is 0
  own_git -C "$at/checkout" pull -q
  run setup
  is 0
  takes_bots 3 || die "setup did not cure it"
}

# A test as the script made it before there were versions: all of version 1 in the test folder itself.
as_before_versions() {
  local part
  rm -f "$test"/v/1/{version,ran} "$test"/v/1/first-bot*.sh
  for part in "$test"/v/1/*; do
    rm -rf "${test:?}/${part##*/}"
    mv "$part" "$test/"
  done
  sed -i "s#$test/v/1/#$test/#g" "$test"/{node,central}.json "$test/bin/t3"
  rm -r "$test/v" "$test/update" "$test/current" "$test/lock"
}

update_takes_a_test_from_before_there_were_versions() {
  keep=1
  talked
  run stop
  is 0
  as_before_versions
  as_before_the_app "$test"
  run start
  is 0
  page_says "{\"version\":\"1\",$all_of_it"
  run status
  says "from before there were versions"
  local before
  before="$(whole "$test/central"; whole "$test/engine"; whole "$test/bin")"
  # The owner's first step: the checkout has the new script.
  publish 2
  own_git -C "$at/checkout" pull -q
  run back --yes
  is 1
  says "no version to go back to"
  # One that does not start leaves that test as it was, too.
  touch "$at/orders/node-refuses-2"
  run update --yes
  is 1
  page_says "{\"version\":\"1\",$all_of_it"
  [ ! -e "$test/current" ] || die "it says that version $(number) runs"
  rm "$at/orders/node-refuses-2"
  before="$(whole "$test/central"; whole "$test/engine"; whole "$test/bin")"
  run update --yes
  is 0
  takes_bots "$(number)" || die "the app still makes no bots"
  page_says "{\"version\":\"2\",$all_of_it"
  [ "$before" = "$(whole "$test/central"; whole "$test/engine"; whole "$test/bin")" ] || die "the old version changed"
  # Without `current` it is not taken for a test that has no other version: the old data have the old devices.
  local now
  now="$(number)"
  rm "$test/current"
  run status
  is 0
  says "does not say which version runs"
  says "Version $now"
  run back --yes
  is 0
  page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
  run status
  says "from before there were versions"
  hides "does not say"
  run update --yes
  is 0
  publish 3
  run update --yes
  is 0
  gone_from_there() { [ ! -e "$test/central.json" ] && [ ! -e "$test/central" ]; }
  until_true gone_from_there
  page_says '{"version":"3","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

update_that_fails_leaves_the_old_version_as_it_was() {
  talked
  publish 2
  local before running
  before="$(whole "$test/v/1")" running="$(pids)"
  still() {
    is 1
    says "$1"
    [ "$(number)" = 1 ] || die "$1: the version is $(number)"
    [ "$before" = "$(whole "$test/v/1")" ] || die "$1: the version that runs changed: $(diff <(echo "$before") <(whole "$test/v/1"))"
    [ "$(cd "$test/v" && echo *)" = 1 ] || die "$1: a part of the new version is there"
    all_run
    page_says "{\"version\":\"1\",$all_of_it"
  }
  untouched() { still "$1"; says "Nothing changed"; [ "$running" = "$(pids)" ] || die "$1: something was started again"; }
  mv "$at/published" "$at/away"
  run update --yes
  untouched "could not be fetched"
  mv "$at/away" "$at/published"
  touch "$at/orders/build-fails"
  run update --yes
  untouched "could not be built"
  says "it does not compile"
  rm "$at/orders/build-fails"
  # No build ended yet, so the next one begins from nothing too. The copy of the data needs room of its own.
  local free
  for free in 10 4000 6000; do
    printf '#!/bin/bash\n[[ "$*" = *avail* ]] || exec /usr/bin/df "$@"\nprintf "Avail\\n%s\\n"\n' "$free" >"$at/path/df"
    chmod 755 "$at/path/df"
    run update --yes
    untouched "not enough room"
  done
  rm "$at/path/df"
  # This one stops the old version, and starts it again. Its programs write in their own data, as at any
  # start: the stand-ins one line each, and everything else is as it was.
  touch "$at/orders/node-refuses-2"
  whole_but_opened() { whole "$1" | grep -v -e /opened -e /engine/caches/ -e ' ./ran$' -e '^./ran '; }
  before="$(whole_but_opened "$test/v/1")"
  run update --yes
  is 1
  says "The new version did not start. So the version from before runs again, and no conversation was lost."
  [ "$(number)" = 1 ] || die "the version is $(number)"
  [ "$before" = "$(whole_but_opened "$test/v/1")" ] || die "the version from before changed: $(diff <(echo "$before") <(whole_but_opened "$test/v/1"))"
  [ "$(sort -u "$test/v/1/central/opened" "$test/v/1/engine/opened")" = 1 ] || die "a new program opened the old data"
  [ "$(cd "$test/v" && echo *)" = 1 ] || die "a part of the new version is there"
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

update_goes_only_forward() {
  talked
  local before first second
  first="$(own_git -C "$at/tree" rev-parse HEAD)"
  publish 2
  second="$(own_git -C "$at/tree" rev-parse HEAD)"
  run update --yes
  is 0
  before="$(whole "$test/v/2")"
  refused() {
    run update --yes
    is 1
    says "does not come after the one that runs"
    says "Nothing changed"
    [ "$(number)" = 2 ] && [ "$before" = "$(whole "$test/v/2")" ] || die "$1: something was installed"
    [ "$(cd "$test/v" && echo *)" = "1 2" ] || die "$1: these versions are there: $(ls "$test/v")"
    page_says "{\"version\":\"2\",$all_of_it"
  }
  # The history goes back to an older version, and then it is written again.
  own_git -C "$at/tree" push -q -f "$at/published" "$first:main"
  refused "an older one"
  own_git -C "$at/tree" reset -q --hard "$first"
  publish other
  refused "another line"
  # One that goes forward, and has no `update` to go on from.
  own_git -C "$at/tree" reset -q --hard "$second"
  own_git -C "$at/tree" rm -q scripts/first-bot-update.sh
  own_git -C "$at/tree" commit -q -m "without update"
  own_git -C "$at/tree" push -q -f "$at/published" HEAD:main
  run update --yes
  is 1
  says "from before \`update\` was there"
  [ "$(number)" = 2 ] && [ "$before" = "$(whole "$test/v/2")" ] || die "one without update was installed"
  run stop
  is 0
}

# What `start` finds after the power went at the step that the case names, and what one more update does.
killed_at() {
  local step="$1" version="$2"
  talked
  publish 2
  hold="$step"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  until_true test -e "$test/update/held"
  all_gone
  wait "$!" 2>/dev/null || true
  hold=
  rm "$test/update/held"
  run start
  is 0
  [[ "$(tail -n 1 <<<"$said")" = "ready: http://127.0.0.1:$page/pair#"* ]] || die "$step: no link"
  all_run
  page_says "{\"version\":\"$version\",$all_of_it"
  [ "$(cat "$test/v/$version/engine/thread")" = "a thread" ] || die "$step: the engine's data are not whole"
  [ "$(sort -u "$test/v/1/central/opened" "$test/v/1/engine/opened")" = 1 ] || die "$step: a new program opened the old data"
  run update --yes
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}
update_killed_once_it_fetched() { killed_at fetched 1; }
update_killed_once_it_checked() { killed_at checked 1; }
update_killed_once_it_built() { killed_at built 1; }
update_killed_once_the_version_is_made() { killed_at made 1; }
update_killed_once_everything_stopped() { killed_at stopped 1; }
update_killed_once_the_data_are_copied() { killed_at copied 1; }
update_killed_once_the_engine_and_the_node_started() { killed_at started 1; }
update_killed_once_the_version_changed_its_name() { killed_at renamed 2; }
update_killed_once_the_page_listens() { killed_at listening 2; }
update_killed_at_its_end() { killed_at changed 2; }

# The power went when the new version had the name and had never listened, and it does not start.
start_goes_back_from_a_version_that_never_ran() {
  talked
  publish 2
  hold=renamed
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  until_true test -e "$test/update/held"
  all_gone
  hold=
  [ "$(number)" = 2 ] || die "the case is another one"
  touch "$at/orders/node-refuses-2"
  run start
  is 0
  says "Going back to the version from before"
  says "ready: http"
  [ "$(number)" = 1 ] || die "the version is $(number)"
  [ ! -e "$test/update/trial" ] || die "it still says that a version was never proven"
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
  # One that ran is not left by itself: something may have been written in it.
  rm "$at/orders/node-refuses-2"
  run update --yes
  is 0
  run stop
  is 0
  touch "$at/orders/node-refuses-2"
  run start
  is 1
  [ "$(number)" = 3 ] || [ "$(number)" = 2 ] || die "it went back from a version that had run"
  page_says ""
}

update_gives_the_build_nothing_of_the_owner() {
  talked
  publish 2
  run update --yes
  is 0
  grep -q '^FOLDBOTS_UPDATE=' "$at/orders/build-environment" || die "the case saw no process of the build"
  ! grep -qF -e MADE-UP-word -e OWNERS_OWN -e ANTHROPIC "$at/orders/build-environment" || die "the owner's environment is in the build"
  grep -qxF "HOME=$test/update/home" "$at/orders/build-environment" || die "the build has the owner's home"
  local one
  for one in "MISE_CONFIG_DIR=$test/update/mise/config" "MISE_STATE_DIR=$test/update/mise/state" "MISE_CACHE_DIR=$test/update/mise/cache" \
    "MISE_CEILING_PATHS=$test/update" "GIT_CEILING_DIRECTORIES=$test/update"; do
    grep -qxF "$one" "$at/orders/build-environment" || die "the build does not have $one"
  done
  # The trust is given to that folder alone, and for that run alone.
  grep -qxF "MISE_TRUSTED_CONFIG_PATHS=$test/update/source" "$at/orders/build-environment" || die "mise is told to trust something else"
  [ -z "$(find "$at/home" -mindepth 1 -newer "$at/orders/session" ! -path "$at/home/.claude*")" ] || die "something was written in the owner's home"
  run stop
  is 0
}

# While it prepares, `stop` ends it, and nothing changed. While it changes, `stop` waits for its end.
stop_ends_an_update_or_waits_for_it() {
  talked
  publish 2
  touch "$at/orders/build-waits"
  rm "$at/orders/build-began"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  local one=$!
  until_true test -e "$at/orders/build-began"
  run status
  says "An update is at work"
  run start
  is 1
  says "Another command is at work"
  run stop
  is 0
  wait "$one" 2>/dev/null && die "an update that was ended says that it is well"
  grep -q "ended before it changed anything" "$at/said" || die "it does not say what it did: $(cat "$at/said")"
  [ -z "$(pieces; naming "FOLDBOTS_UPDATE=$test")" ] || die "something still runs"
  [ "$(number) $(cd "$test/v" && echo *)" = "1 1" ] || die "a part of the new version is there"
  rm "$at/orders/build-waits"
  run start
  is 0
  touch "$at/orders/node-waits-2"
  rm -f "$at/orders/node-began"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  one=$!
  until_true test -e "$at/orders/node-began"
  (as_owner "$script" stop) </dev/null >"$at/stopped" 2>&1 &
  local two=$!
  until_true grep -q "Waiting for \`update\` to end" "$at/stopped"
  # A key on the terminal does not end it here either.
  kill -INT "$one"
  sleep 1
  { runs "$one" && runs "$two"; } || die "one of them did not wait"
  rm "$at/orders/node-waits-2"
  wait "$one" || die "the update did not go on to its end: $(cat "$at/said")"
  wait "$two" || die "stop failed: $(cat "$at/stopped")"
  [ "$(number)" = 2 ] && [ -z "$(pieces)" ] || die "it did not change the version and then stop"
}

# Only the script is killed, and its build goes on without it. The next command ends that.
stop_ends_the_build_of_a_killed_update() {
  talked
  publish 2
  touch "$at/orders/build-waits"
  rm "$at/orders/build-began"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  local one=$!
  until_true test -e "$at/orders/build-began"
  kill -KILL "$one"
  wait "$one" 2>/dev/null || true
  [ -n "$(naming "FOLDBOTS_UPDATE=$test")" ] || die "the build ended with the script, so this proves nothing"
  run stop
  is 0
  [ -z "$(naming "FOLDBOTS_UPDATE=$test")" ] || die "the build still runs"
}

# Only the script is killed, and the new version's own goes on. A `start` waits for that, and takes nothing
# from under it.
start_waits_for_what_a_killed_update_began() {
  talked
  publish 2
  touch "$at/orders/node-waits-2"
  rm -f "$at/orders/node-began"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  local one=$!
  until_true test -e "$at/orders/node-began"
  kill -KILL "$one"
  wait "$one" 2>/dev/null || true
  (as_owner "$script" start) </dev/null >"$at/started" 2>&1 &
  one=$!
  sleep 6
  runs "$one" || die "start did not wait: $(cat "$at/started")"
  rm "$at/orders/node-waits-2"
  code=0
  wait "$one" || code=$?
  said="$(cat "$at/started")"
  is 1
  says "The test is running already"
  all_run
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

update_goes_on_when_the_connection_drops() {
  talked
  publish 2
  touch "$at/orders/build-waits"
  rm "$at/orders/build-began"
  (as_owner script -qec "$script update --yes" /dev/null) </dev/null >/dev/null 2>&1 &
  local one=$!
  until_true test -e "$at/orders/build-began"
  kill -KILL "$one"
  wait "$one" 2>/dev/null || true
  rm "$at/orders/build-waits"
  until_true no_script
  [ "$(number)" = 2 ] || die "it did not go on"
  all_run
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# The list is the owner's, and not of the version that was made when it was shorter.
back_keeps_closed_what_was_closed_since() {
  talked
  publish 2
  run update --yes
  is 0
  echo "$at/home/Private" >>"$test/never"
  run stop
  is 0
  run start
  is 0
  forbids 2 "$at/home/Private" || die "what the owner wrote does not count"
  code=0
  said="$(as_owner PATH="$at/home/typed/bin:$at/path:$at/path/system:/usr/bin:/bin" "$script" back --yes 2>&1 </dev/null)" || code=$?
  is 0
  [ "$(number)" = 1 ] || die "the version is $(number)"
  forbids 1 "$at/home/Private" || die "back opens what the owner closed"
  forbids 1 "$at/home/typed/bin" || die "it does not know what the terminal knows"
  run stop
  is 0
}

update_that_does_not_start_keeps_closed_what_was_closed_since() {
  talked
  publish 2
  echo "$at/home/Private" >>"$test/never"
  touch "$at/orders/node-refuses-2"
  run update --yes
  is 1
  says "the version from before runs again"
  [ "$(number)" = 1 ] || die "the version is $(number)"
  forbids 1 "$at/home/Private" || die "the way back opens what the owner closed"
  run stop
  is 0
}

back_lets_no_device_in() {
  talked
  run back --yes
  is 1
  says "no version to go back to"
  publish 2
  run update --yes
  is 0
  # The phone was stolen and removed since, and more was said.
  echo laptop >"$test/v/2/central/devices"
  echo "a later message" >>"$test/v/2/central/said"
  run back
  is 1
  says "loses every message"
  says "Every device goes out"
  says "Nothing was done"
  page_says '{"version":"2","said":["a message of the owner","a later message"],"devices":["laptop"]}'
  : >"$at/orders/doors"
  local later
  later="$(whole "$test/v/2/central" | grep said)"
  run back --yes
  is 0
  [[ "$(tail -n 1 <<<"$said")" = "ready: http://127.0.0.1:$page/pair#"* ]] || die "no link for the devices that went out"
  [ "$(number)" = 1 ] || die "the version is $(number)"
  all_run
  page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
  # At the page's own port the old list was never open, not for a moment.
  grep -q "^$page 1 " "$at/orders/doors" || die "the case saw no service at the page's port"
  ! grep -E "^$page 1 ." "$at/orders/doors" || die "a device could come in"
  [ "$later" = "$(whole "$test/v/2/central" | grep said)" ] || die "what was left behind changed"
  # The newest is offered again, and it goes on from what runs now.
  run update --yes
  is 0
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
  # One that does not start brings back what ran.
  touch "$at/orders/node-refuses-1"
  run back --yes
  is 1
  says "runs again"
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

an_old_checkout_acts_on_the_version_that_runs() {
  talked
  publish 2
  run update --yes
  is 0
  local command
  [ "$(cat "$at/checkout/tag")" = 1 ] || die "the checkout moved"
  for command in status link restart-server stop start; do
    run "$command"
    is 0
    says "by the script of 2"
    [ "$command" = stop ] || page_says "{\"version\":\"2\",$all_of_it"
    [ "$command" != stop ] || [ -z "$(pieces)" ] || die "a piece still runs"
  done
  [ "$(sort -u "$test/v/1/central/opened")" = 1 ] || die "the old data were opened"
  run clean --yes
  is 0
  says "by the script of 2"
  [ ! -e "$test" ] || die "the folder is still there"
}

# A setup that fails in the middle used to leave a mix of old and new programs.
setup_again_changes_nothing_until_it_is_whole() {
  talked
  run stop
  is 0
  local before
  before="$(whole "$test/v/1")"
  touch "$at/orders/build-fails"
  run setup --name Nina
  is 1
  [ "$before" = "$(whole "$test/v/1")" ] && [ "$(number)" = 1 ] || die "a setup that failed changed what runs"
  run start
  is 0
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
  rm "$at/orders/build-fails"
  run setup --name Nina
  is 0
  [ "$(number)" = 2 ] || die "the version is $(number)"
  grep -q '"name": "Nina"' "$test/v/2/central.json" || die "the new name is not there"
  run start
  is 0
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

# The address comes from the checkout, by https, and with no password that is in it.
setup_writes_down_where_newer_versions_come_from() {
  versions
  local has wanted
  while IFS='|' read -r has wanted; do
    own_git -C "$at/checkout" remote set-url origin "$has"
    rm -rf "$test"
    code=0
    said="$(as_owner FOLDBOTS_TEST_SOURCE= "$script" setup 2>&1 </dev/null)" || code=$?
    is 0
    [ "$(sed -n 's/^address=//p' "$test/update/from")" = "$wanted" ] || die "$has gives: $(cat "$test/update/from")"
    [ "$(sed -n 's/^branch=//p' "$test/update/from")" = main ] || die "it follows another branch"
    hides MadeUpPassword
  done <<END
https://git.example/a/b.git|https://git.example/a/b.git
https://me:MadeUpPassword@git.example/a/b.git|https://git.example/a/b.git
git@git.example:a/b.git|https://git.example/a/b.git
ssh://git@git.example/a/b.git|https://git.example/a/b.git
ssh://git@git.example:443/a/b.git|
git@git.example:443/a/b.git|https://git.example/443/a/b.git
https://git.example:8443/a/b.git|https://git.example:8443/a/b.git
http://git.example/a/b.git|
END
  run start
  is 0
  code=0
  said="$(as_owner FOLDBOTS_TEST_SOURCE= "$script" update --yes 2>&1 </dev/null)" || code=$?
  is 1
  says "There is no address"
  run stop
  is 0
}

# A test folder inside a repository of the owner's, as in a home whose settings are kept in git, and a clone
# that a death in the middle left as $1 makes it. git looks for a repository in the folders above, so without
# care the update would fetch into the owner's, and write over the files there.
puts_a_repository_above() {
  up="$at/up" test="$at/up/test"
  above() { (cd "$up" && find . -path ./test -prune -o -printf '%p %y %m %s %T@\n' | sort && find . -path ./test -prune -o -type f -exec sha256sum {} + | sort); }
  mkdir "$up"
  own_git -C "$up" init -q
  echo committed >"$up/tag"
  echo /test >"$up/.gitignore"
  own_git -C "$up" add -A
  own_git -C "$up" commit -q -m "the owner's"
  echo "changed, and in no commit" >"$up/tag"
  echo "in no commit" >"$up/notes"
}
below_a_repository() {
  local up before
  puts_a_repository_above
  talked
  publish 2
  own_git clone -q "$at/published" "$test/update/source"
  "$1" "$test/update/source"
  before="$(above)"
  run update --yes
  [ "$before" = "$(above)" ] || die "the repository above changed: $(diff <(echo "$before") <(above))"
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  [ "$(own_git -C "$test/update/source" rev-parse --show-toplevel)" = "$test/update/source" ] || die "the clone is not there"
  run stop
  is 0
}
is_empty() { find "$1" -mindepth 1 -delete; }
has_an_empty_head() { : >"$1/.git/HEAD"; }
has_no_git() { rm -rf "$1/.git"; }
update_with_an_empty_clone_stays_out_of_the_repository_above() { below_a_repository is_empty; }
update_with_a_clone_with_no_head_stays_out_of_the_repository_above() { below_a_repository has_an_empty_head; }
update_with_a_clone_with_no_git_stays_out_of_the_repository_above() { below_a_repository has_no_git; }

# A checkout whose git is broken, in such a repository: the address and the commit of that one are not
# the checkout's.
setup_takes_nothing_from_a_repository_above() {
  versions
  own_git -C "$at" init -q
  own_git -C "$at" commit -q --allow-empty -m "the owner's"
  own_git -C "$at" remote add origin https://git.example/settings.git
  : >"$at/checkout/.git/HEAD"
  code=0
  said="$(as_owner FOLDBOTS_TEST_SOURCE= "$script" setup 2>&1 </dev/null)" || code=$?
  is 0
  [ -z "$(sed -n 's/^address=//p' "$test/update/from")" ] || die "it took the address of the repository above"
  [ -z "$(sed -n 's/^commit=//p' "$test/v/1/version")" ] || die "it took the commit of the repository above"
  run start
  is 0
  # Here it is the script of the version that looks, from the test folder.
  code=0
  said="$(as_owner FOLDBOTS_TEST_SOURCE= "$script" update --yes 2>&1 </dev/null)" || code=$?
  is 1
  says "There is no address"
  run stop
  is 0
}

# After an update, the checkout is older than what runs.
setup_from_an_older_checkout_is_refused() {
  talked
  publish 2
  run update --yes
  is 0
  run stop
  is 0
  local before
  all_there() { whole "$test/v"; whole "$test/claude"; whole "$test/bots"; cat "$test/made-by-first-bot" "$test/current" "$test/update/from"; }
  before="$(all_there)"
  refused() {
    run setup --name Nina
    is 1
    says "$1"
    says "$2"
    says "Nothing was changed"
    [ "$before" = "$(all_there)" ] || die "$1: something changed: $(diff <(echo "$before") <(all_there))"
  }
  refused "cannot tell" "git pull"
  # Now it knows the newer commit, and its files are still the old ones.
  own_git -C "$at/checkout" fetch -q
  refused "is older than" "git pull"
  hides "loses every conversation"
  # With no git of its own, whatever is above it.
  own_git -C "$at" init -q
  own_git -C "$at" commit -q --allow-empty -m "the owner's"
  mv "$at/checkout/.git" "$at/away"
  refused "cannot tell" "a folder that git cloned"
  hides "git pull"
  # Each way that it says works.
  own_git clone -q "$at/published" "$at/cloned"
  script="$at/cloned/scripts/first-bot.sh"
  run setup --name Nina
  is 0
  [ "$(number)" = 3 ] || die "the version is $(number)"
  script="$at/checkout/scripts/first-bot.sh"
  mv "$at/away" "$at/checkout/.git"
  own_git -C "$at/checkout" pull -q
  run setup --name Nina
  is 0
  [ "$(number)" = 4 ] || die "the version is $(number)"
  run start
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# What `back` left has the messages since the update. Only an update that is done takes them away.
update_that_is_not_done_keeps_what_back_left() {
  talked
  publish 2
  run update --yes
  is 0
  echo "a later message" >>"$test/v/2/central/said"
  run back --yes
  is 0
  local left running answer
  left="$(whole "$test/v/2")" running="$(pids)"
  kept() {
    [ "$(cd "$test/v" && echo *)" = "1 2" ] || die "$1: these versions are there: $(ls "$test/v")"
    [ "$left" = "$(whole "$test/v/2")" ] || die "$1: what back left changed"
    [ "$(number)" = 1 ] && [ "$running" = "$(pids)" ] || die "$1: something was started again"
  }
  # Only the whole word is a yes. A half version goes at any time.
  for answer in no y maybe ""; do
    mkdir -p "$test/v/7/bin"
    at_a_terminal update
    answered "$answer"
    is 1
    says "Nothing was done"
    kept "answered '$answer'"
  done
  # One that is ended at its question.
  at_a_terminal update
  kill -TERM "$(cut -d ' ' -f 2 "$test/lock")"
  wait "$terminal" && die "an update that was ended says that it is well"
  grep -q "ended before it changed anything" "$at/shown" || die "it does not say what it did: $(cat "$at/shown")"
  kept "ended at its question"
  mv "$at/published" "$at/away"
  run update --yes
  is 1
  says "could not be fetched"
  kept "no network"
  mv "$at/away" "$at/published"
  touch "$at/orders/build-fails"
  run update --yes
  is 1
  kept "a build that fails"
  rm "$at/orders/build-fails"
  at_a_terminal update
  answered yes
  is 0
  # It goes a while later: see updater_deletes_old_versions_later.
  [ "$(cd "$test/v" && echo *)" = "1 2 3" ] || die "these versions are there: $(ls "$test/v")"
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

# The page's service says that it listens, and dies a moment later.
update_goes_back_when_the_page_dies_at_once() {
  talked
  publish 2
  touch "$at/orders/server-dies-2"
  run update --yes
  is 1
  says "The new version did not start"
  hides "Updated"
  [ "$(number)" = 1 ] || die "the version is $(number)"
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

# The start of the new version is killed, so it stops nothing of what it began.
update_goes_back_when_the_new_start_is_killed() {
  talked
  publish 2
  touch "$at/orders/node-waits-2"
  rm -f "$at/orders/node-began"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  local one=$!
  until_true test -e "$at/orders/node-began"
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL $(naming "FOLDBOTS_UPDATE=$test")
  code=0
  wait "$one" || code=$?
  said="$(cat "$at/said")"
  is 1
  says "the version from before runs again"
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

update_says_when_only_setup_has_the_answer() {
  talked
  publish 2
  local running
  running="$(pids)"
  # As if the new version asked for something that no earlier setup did.
  sed -i '/^model=/d' "$test/made-by-first-bot"
  run update --yes
  is 1
  says "needs an answer that only setup asks"
  says "Nothing changed"
  hides "could not be built"
  [ "$(number) $(cd "$test/v" && echo *)" = "1 1" ] && [ "$running" = "$(pids)" ] || die "something changed"
  # What it says to do works.
  own_git -C "$at/checkout" pull -q
  run stop
  is 0
  run setup
  is 0
  run start
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# git's settings are the owner's, and could send the fetch anywhere.
update_uses_no_git_settings_but_its_own() {
  talked
  publish 2
  local where
  # Nor those in the home of the test's T3 Code, where something else could write.
  for where in "$at/home" "$test/engine-home"; do
    mkdir -p "$where/.config/git"
    printf '[url "/nowhere/"]\n\tinsteadOf = %s\n' "$at/published" | tee "$where/.gitconfig" >"$where/.config/git/config"
  done
  run update --yes
  is 0
  says "Updated: version 2"
  run stop
  is 0
}

# The path of mise is written down, and a mise can move, or be a wrong one.
update_finds_mise_again() {
  talked
  publish 2
  mkdir "$at/wrong"
  printf '#!/bin/bash\nexit 1\n' >"$at/wrong/mise"
  chmod 755 "$at/wrong/mise"
  sed -i "s#^mise=.*#mise=$at/wrong/mise#" "$test/update/from"
  run update --yes
  is 0
  grep -qxF "mise=$at/path/mise" "$test/update/from" || die "it did not write it down: $(cat "$test/update/from")"
  [ "$(grep -c = "$test/update/from")" = 6 ] || die "something else is written: $(cat "$test/update/from")"
  run stop
  is 0
}

# At its question `back` did nothing yet, so it holds nobody up.
stop_ends_a_back_that_asks() {
  talked
  publish 2
  run update --yes
  is 0
  local before one
  before="$(cat "$test/v/1/central/devices")"
  at_a_terminal back
  (as_owner "$script" stop) </dev/null >"$at/stopped" 2>&1 &
  one=$!
  over() { ! runs "$one"; }
  patience=40
  until_true over
  wait "$one" || die "stop failed: $(cat "$at/stopped")"
  wait "$terminal" && die "a back that was ended says that it is well"
  grep -q "Nothing was done" "$at/shown" || die "it does not say what it did: $(cat "$at/shown")"
  [ "$(number)" = 2 ] && [ "$before" = "$(cat "$test/v/1/central/devices")" ] && [ -z "$(pieces)" ] || die "something changed"
}

# git was killed in the clone, and left its locks.
update_goes_on_after_a_git_that_died() {
  talked
  publish 2
  run update --yes
  is 0
  local lock
  for lock in index HEAD config shallow packed-refs refs/remotes/new; do : >"$test/update/source/.git/$lock.lock"; done
  publish 3
  run update --yes
  is 0
  page_says "{\"version\":\"3\",$all_of_it"
  run stop
  is 0
}

# Newer versions come from a server that says nothing from now on. $at/silent.asked is there once it was asked.
from_a_silent_server() {
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const { writeFileSync } = require("fs");
    const silent = require("net").createServer((asked) => { asked.on("error", () => {}); writeFileSync(process.argv[1] + ".asked", ""); });
    silent.listen(0, "127.0.0.1", () => writeFileSync(process.argv[1], `${silent.address().port}\n`));
    setTimeout(() => process.exit(), 900_000)' "$at/silent" &
  silent=$!
  until_true test -s "$at/silent"
  sed -i "s#^address=.*#address=https://127.0.0.1:$(cat "$at/silent")/a/b.git#" "$test/update/from"
}

# The script is killed while git waits for a server that says nothing. Nobody waits for that git.
stop_ends_the_fetch_of_a_killed_update() {
  talked
  local one signal silent typed
  from_a_silent_server
  # HUP is what an SSH connection that drops sends, and it ends the update by itself.
  for typed in "KILL stop" "HUP stop" "KILL start" "KILL update"; do
    signal="${typed% *}"
    rm -f "$at/silent.asked"
    (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
    one=$!
    until_true test -e "$at/silent.asked"
    kill "-$signal" "$one"
    wait "$one" 2>/dev/null || true
    [ "$signal" = KILL ] || grep -q "ended before it changed anything" "$at/said" || die "it does not say what it did: $(cat "$at/said")"
    # An update would wait for the server itself, so this one has no address.
    [ "$typed" != "KILL update" ] || sed -i 's#^address=.*#address=none#' "$test/update/from"
    (as_owner "$script" "${typed#* }") </dev/null >"$at/stopped" 2>&1 &
    one=$!
    over() { ! runs "$one"; }
    patience=40
    until_true over
    patience=300
    code=0
    wait "$one" || code=$?
    said="$(cat "$at/stopped")"
    [ -z "$(naming "FOLDBOTS_FETCH=$test")" ] || die "$typed: the fetch still runs"
    case "$typed" in
      *start) is 1; says "running already"; continue ;;
      *update) is 1; says "There is no address"; continue ;;
    esac
    is 0
    [ -z "$(pieces)" ] || die "$typed: something still runs"
    run start
    is 0
    page_says "{\"version\":\"1\",$all_of_it"
  done
  kill "$silent"
  run stop
  is 0
}

# The power went when the new version had the name and had never listened, and what is typed is `update`.
killed_once_renamed() {
  talked
  publish 2
  hold=renamed
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  until_true test -e "$test/update/held"
  all_gone
  hold=
  rm "$test/update/held"
  [ "$(number)" = 2 ] || die "the case is another one"
}
update_first_ends_what_a_killed_one_began() {
  killed_once_renamed
  run update --yes
  is 0
  says "You have the newest version"
  says "It runs"
  all_run
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
  run update --yes
  is 0
  says "You have the newest version"
  says "The test is not running"
}
update_never_goes_back_to_a_version_that_never_ran() {
  killed_once_renamed
  publish 3
  touch "$at/orders/node-refuses-2" "$at/orders/node-refuses-3"
  run update --yes
  is 1
  [ "$(number)" = 1 ] || die "the version is $(number)"
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

# No byte can be written once the new version has the name, as on a disk that is full, and then that version
# does not start. The limit is on the size of a file, which fails a write as a full disk does.
update_leaves_a_version_when_the_disk_is_full() {
  talked
  publish 2
  touch "$at/orders/node-waits-2" "$at/orders/server-dies-2"
  rm -f "$at/orders/node-began"
  # It would bring everything back before `start` does: see updater_brings_all_back_when_there_is_room_again.
  kill -KILL "$(pid updater)"
  { code=0; (as_owner /usr/bin/env --ignore-signal=XFSZ "$script" update --yes) </dev/null 2>&1 || code=$?; echo "ended with $code"; } | cat >"$at/said" &
  local one=$!
  until_true test -e "$at/orders/node-began"
  prlimit --pid "$(cut -d ' ' -f 2 "$test/lock")" --fsize=0
  rm "$at/orders/node-waits-2"
  wait "$one"
  cat "$at/said"
  grep -qx "ended with 1" "$at/said" || die "it does not say that it failed"
  ! grep -q "runs again" "$at/said" || die "it says that a version runs"
  [ "$(number)" = 2 ] || die "\`current\` holds '$(number)'"
  # There is room again. The new version still does not start.
  run start
  is 0
  says "Going back to the version from before"
  [ "$(number)" = 1 ] || die "the version is $(number)"
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

# `current` is empty, or gone. The version that ran last is taken, and not the highest one: that is what
# `back` left here.
start_finds_the_version_when_current_is_lost() {
  talked
  # One that only `start` ever started.
  run stop
  is 0
  rm "$test/current"
  run start
  is 0
  page_says "{\"version\":\"1\",$all_of_it"
  publish 2
  run update --yes
  is 0
  run back --yes
  is 0
  run stop
  is 0
  local how
  for how in emptied gone; do
    if [ "$how" = gone ]; then rm "$test/current"; else : >"$test/current"; fi
    run status
    is 0
    says "does not say which version runs"
    says "Version 1"
    # A command that only reads writes nothing.
    if [ "$how" = gone ]; then [ ! -e "$test/current" ]; else [ ! -s "$test/current" ]; fi || die "$how: status wrote \`current\`"
    run start
    is 0
    [ "$(number)" = 1 ] || die "$how: the version is $(number)"
    page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
    # `start` writes it at its end too, and this one only when it gets the lock.
    rm "$test/current"
    run restart-server
    is 0
    [ -e "$test/current" ] && [ "$(number)" = 1 ] || die "$how: restart-server did not write \`current\` again"
    run stop
    is 0
  done
}

# The file that says that a version is whole is lost, and with it which one was in use. What was said is there.
update_and_setup_keep_what_was_said_in_a_version_that_does_not_look_whole() {
  talked
  publish 2
  run update --yes
  is 0
  echo "a later message" >>"$test/v/2/central/said"
  run stop
  is 0
  rm "$test/v/2/version"
  publish 3
  run update --yes
  is 0
  grep -qx "a later message" "$test/v/2/central/said" || die "update deleted what was said"
  [ "$(number)" = 3 ] || die "the version is $(number)"
  run stop
  is 0
  rm "$test"/v/*/version "$test/current"
  echo "the last message" >>"$test/v/3/central/said"
  own_git -C "$at/checkout" pull -q
  run start
  is 1
  says "it starts without what was said in $test/v/1, $test/v/2, $test/v/3."
  run setup
  is 0
  says "What was said in $test/v/1, $test/v/2, $test/v/3 is not in this version"
  grep -qx "the last message" "$test/v/3/central/said" || die "setup deleted what was said"
  grep -qx "a later message" "$test/v/2/central/said" || die "setup deleted what was said"
}

# The first setup was killed when its version was whole and nothing named it yet.
setup_begins_again_after_one_that_was_killed_at_its_end() {
  run setup
  is 0
  rm "$test/current"
  run setup
  is 0
  hides "integer"
  hides "first-bot.sh: line"
  [ "$(cd "$test/v" && echo "$(number) of" *)" = "1 of 1" ] || die "these versions are there: $(ls "$test/v")"
}

# What `back` left goes only once the version that `setup` made has run for a while.
setup_keeps_what_back_left() {
  keep=20
  talked
  publish 2
  run update --yes
  is 0
  echo "a later message" >>"$test/v/2/central/said"
  run back --yes
  is 0
  run stop
  is 0
  own_git -C "$at/checkout" pull -q
  run setup
  is 0
  [ "$(number)" = 3 ] || die "the version is $(number)"
  grep -qx "a later message" "$test/v/2/central/said" || die "setup deleted what back left"
  run start
  is 0
  are_there() { [ "$(cd "$test/v" && echo *)" = "$1" ]; }
  until_true are_there "1 3"
  run stop
  is 0
}

# A test from before there were versions lost its `central.json`, and what was said is there. No command starts
# another version in its place, and `setup` takes all of it along.
a_lost_file_of_the_version_from_before_loses_no_conversation() {
  talked
  publish 2
  own_git -C "$at/checkout" pull -q
  run stop
  is 0
  as_before_versions
  local how command
  for how in "never updated" "gone back to"; do
    if [ "$how" = "gone back to" ]; then
      run update --yes
      is 0
      run back --yes
      is 0
      echo "a later message" >>"$test/central/said"
      run stop
      is 0
    fi
    cp "$test/central.json" "$at/central.json"
    rm "$test/central.json"
    for command in status start link "update --yes" "back --yes" stop; do
      # shellcheck disable=SC2086 # The command and its flag.
      run $command
      if [ "$command" = stop ]; then
        is 0
      else
        is 1
        says "$test/central.json is lost"
        says "starts with all of them: scripts/first-bot.sh setup"
      fi
      [ ! -e "$test/current" ] || die "$how: after $command version $(number) is the one that runs"
      [ -z "$(pieces)" ] || die "$how: $command started something"
    done
    [ "$how" = "never updated" ] || break
    mv "$at/central.json" "$test/central.json"
  done
  run setup
  is 0
  says "Every conversation of the version that lost its central.json is in the new one"
  [ "$(cat "$test/central/said")" = "a message of the owner"$'\n'"a later message" ] || die "setup deleted what was said"
  run start
  is 0
  page_says '{"version":"2","said":["a message of the owner","a later message"],"devices":[]}'
  [ "$(cat "$test/v/$(number)/engine/thread")" = "a thread" ] || die "the engine's data did not come"
  run stop
  is 0
}

# The same, and what says that it ran last is lost too: another version is taken, and nothing is deleted.
update_and_setup_keep_what_was_said_in_a_version_from_before_that_lost_more() {
  from_before_versions
  run back --yes
  is 0
  echo "a later message" >>"$test/central/said"
  run stop
  is 0
  rm "$test/central.json" "$test/ran"
  publish 3
  run update --yes
  is 0
  grep -qx "a later message" "$test/central/said" || die "update deleted what was said"
  run stop
  is 0
  own_git -C "$at/checkout" pull -q
  run setup
  is 0
  grep -qx "a later message" "$test/central/said" || die "setup deleted what was said"
  # Without T3 Code's half there is nothing that a version can go on with, and it says so.
  rm -r "$test/v" "$test/current" "$test/engine"
  run start
  is 1
  says "it starts without what was said in $test."
  run setup
  is 0
  says "What was said in $test is not in this version"
  grep -qx "a later message" "$test/central/said" || die "setup deleted what was said"
}

# Nobody knows which version runs, and it cannot be written down again.
stop_and_clean_need_no_current() {
  talked
  local how
  for how in unwritable "of no version"; do
    : >"$test/current"
    mkdir "$test/current.new"
    [ "$how" = unwritable ] || mv "$test/v/1/version" "$at/away"
    run stop
    is 0
    [ -z "$(pieces)" ] || die "$how: something still runs"
    run start
    is 1
    [ -z "$(pieces)" ] || die "$how: start started something"
    [ "$how" = unwritable ] || mv "$at/away" "$test/v/1/version"
    rmdir "$test/current.new"
    run start
    is 0
    page_says "{\"version\":\"1\",$all_of_it"
  done
  : >"$test/current"
  mkdir "$test/current.new"
  rm "$test/v/1/version"
  run clean --yes
  is 0
  [ -z "$(pieces)" ] && [ ! -e "$test" ] || die "clean left something"
}

# The power went while `back` had taken the devices out and started nothing.
back_killed_once_the_devices_are_out() {
  talked
  publish 2
  run update --yes
  is 0
  hold=closed
  (as_owner "$script" back --yes) </dev/null >"$at/said" 2>&1 &
  until_true test -e "$test/update/held"
  all_gone
  hold=
  rm "$test/update/held"
  [ ! -s "$test/v/1/central/devices" ] || die "the case is another one"
  run start
  is 0
  all_run
  page_says "{\"version\":\"2\",$all_of_it"
  run back --yes
  is 0
  page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

# The promise between versions: one that cannot start says so, and starts nothing.
start_of_one_version_by_another_looks_first() {
  talked
  run stop
  is 0
  mkdir -p "$test/engine-home/.local/bin"
  cp "$at/path/the-program" "$test/engine-home/.local/bin/claude"
  run version-start 1
  is 1
  says "There are programs in"
  [ -z "$(pieces)" ] || die "something was started"
}

# A test from before there were versions that was updated, and a `back` that stays where that version has just
# got its name again, and its page's service has not started.
from_before_versions() {
  talked
  run stop
  is 0
  as_before_versions
  run start
  is 0
  publish 2
  own_git -C "$at/checkout" pull -q
  run update --yes
  is 0
}
held_at_the_version_from_before() {
  from_before_versions
  hold=renamed
  (as_owner "$script" back --yes) </dev/null >"$at/said" 2>&1 &
  held=$!
  until_true test -e "$test/update/held"
  hold=
}
it_is_back() {
  [ ! -e "$test/current" ] || die "it says that version $(number) runs"
  page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
}
back_is_not_undone_by_who_only_looks() {
  held_at_the_version_from_before
  run status
  says "from before there were versions"
  run link
  is 1
  [ ! -e "$test/current" ] || die "who only looks wrote that version $(number) runs"
  rm "$test/update/held"
  wait "$held" || die "back failed: $(cat "$at/said")"
  it_is_back
  run stop
  is 0
  run start
  is 0
  it_is_back
  run stop
  is 0
}
back_killed_once_the_version_from_before_has_its_name() {
  held_at_the_version_from_before
  all_gone
  wait "$held" 2>/dev/null || true
  rm "$test/update/held"
  run start
  is 0
  it_is_back
  run stop
  is 0
}

# The page's service of that version starts once more to take the devices out, and not to stay.
back_to_the_version_from_before_that_fails_says_where_its_words_are() {
  from_before_versions
  mv "$test/bin/foldbots-server" "$test/bin/the-server"
  # shellcheck disable=SC2016 # It is the other script's.
  printf '#!/bin/bash\n[[ "$2" != */central.json ]] || exit 1\nexec %q "$@"\n' "$test/bin/the-server" >"$test/bin/foldbots-server"
  chmod 755 "$test/bin/foldbots-server"
  run back --yes
  is 1
  says "So the version from before runs again"
  says "if anything, is in $test until the next update"
  [ -e "$test/central/said" ] || die "what was said there is not there"
  [ "$(number)" = 1 ] || die "the version is $(number)"
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# A hand put something else in the place of the clone, and it leads to another repository of the owner's. No
# death does that. Nothing of the other one may change.
beside_a_repository() {
  local beside="$at/beside" before
  talked
  own_git clone -q "$at/published" "$beside"
  echo "changed, and in no commit" >"$beside/tag"
  echo "in no commit" >"$beside/notes"
  mkdir "$beside/.cache" "$beside/dist"
  echo "ignored" >"$beside/dist/.env"
  publish 2
  "$1" "$test/update/source" "$beside"
  before="$(whole "$beside")"
  run update --yes
  [ "$before" = "$(whole "$beside")" ] || die "the other repository changed: $(diff <(echo "$before") <(whole "$beside"))"
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  [ ! -L "$test/update/source" ] && [ -d "$test/update/source/.git" ] || die "the clone was not made again"
  run stop
  is 0
}
is_a_link() { ln -s "$2" "$1"; }
has_a_link_for_git() { own_git clone -q "$at/published" "$1"; rm -rf "$1/.git"; ln -s "$2/.git" "$1/.git"; }
has_a_file_for_git() { own_git clone -q "$at/published" "$1"; rm -rf "$1/.git"; echo "gitdir: $2/.git" >"$1/.git"; }
shares_its_git() { own_git clone -q "$at/published" "$1"; echo "$2/.git" >"$1/.git/commondir"; }
has_a_link_in_git() { own_git clone -q "$at/published" "$1"; rm -rf "$1/.git/refs"; ln -s "$2/.git/refs" "$1/.git/refs"; }
update_with_a_link_for_a_clone_stays_out_of_the_other_repository() { beside_a_repository is_a_link; }
update_with_a_link_for_git_stays_out_of_the_other_repository() { beside_a_repository has_a_link_for_git; }
update_with_a_file_for_git_stays_out_of_the_other_repository() { beside_a_repository has_a_file_for_git; }
update_with_a_shared_git_stays_out_of_the_other_repository() { beside_a_repository shares_its_git; }
update_with_a_link_in_git_stays_out_of_the_other_repository() { beside_a_repository has_a_link_in_git; }

# As a power cut leaves them: each file is there, with nothing in it.
emptied_objects() { find "$test/update/source/.git/objects" -type f -exec chmod u+w {} + -exec truncate -s 0 {} +; }
# The clone lost what is in it, and still says which commit it is at.
update_makes_a_broken_clone_again() {
  talked
  publish 2
  run update --yes
  is 0
  publish 3
  emptied_objects
  # It says no more than what is so: here the address is what fails.
  mv "$at/published" "$at/away"
  run update --yes
  is 1
  says "could not be fetched from $at/published into $test/update/source"
  mv "$at/away" "$at/published"
  run update --yes
  is 0
  emptied_objects
  publish 4
  run update --yes
  is 0
  page_says "{\"version\":\"4\",$all_of_it"
  run stop
  is 0
  # A link that leads nowhere is no clone either.
  rm -rf "$test/update/source"
  ln -s "$at/nowhere" "$test/update/source"
  publish 5
  run update --yes
  is 0
  [ ! -e "$at/nowhere" ] || die "it wrote where the link leads"
  run stop
  is 0
}

# Only git says that a clone is broken, and one that a signal ended says nothing.
update_keeps_a_clone_that_nothing_says_is_broken() {
  talked
  publish 2
  run update --yes
  is 0
  publish 3
  local mark="$test/update/source/.git/the-same"
  touch "$mark"
  # The script calls git by its whole path.
  cat >"$at/git" <<END
#!/bin/bash
case " \$* " in *" \$(cat "$at/orders/git-ends") "*) kill -TERM \$\$ ;; esac
exec /usr/bin/git "\$@"
END
  chmod 755 "$at/git"
  sed -i "s#/usr/bin/git #$at/git #" "$test/v/2/first-bot.sh"
  grep -qF "$at/git " "$test/v/2/first-bot.sh" || die "the case is another one"
  mv "$at/published" "$at/away"
  local ended
  for ended in none fsck; do
    echo "$ended" >"$at/orders/git-ends"
    run update --yes
    is 1
    [ -e "$mark" ] || die "ended: $ended: the clone was made again"
  done
  mv "$at/away" "$at/published"
  emptied_objects
  echo fetch >"$at/orders/git-ends"
  run update --yes
  is 1
  [ -e "$mark" ] || die "ended: fetch: the clone was made again"
  echo none >"$at/orders/git-ends"
  run update --yes
  is 0
  [ ! -e "$mark" ] || die "the broken one was not made again"
  run stop
  is 0
}

# The power goes while a clone that is of no use is deleted: what is left of it is not where the clone is.
update_killed_while_it_deletes_a_clone() {
  talked
  publish 2
  own_git clone -q "$at/published" "$test/update/source"
  : >"$test/update/source/.git/HEAD"
  cat >"$at/path/rm" <<END
#!/bin/bash
for last; do :; done
case "\$last" in
  */update/source | */update/source.old) [ ! -e "\$last" ] || { touch "$at/orders/rm-began"; sleep 600; } ;;
esac
exec /usr/bin/rm "\$@"
END
  chmod 755 "$at/path/rm"
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  until_true test -e "$at/orders/rm-began"
  all_gone
  /usr/bin/rm "$at/path/rm"
  [ ! -e "$test/update/source" ] || die "half a clone is where the clone is"
  run start
  is 0
  run update --yes
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  [ ! -e "$test/update/source.old" ] || die "what was left of the clone is still there"
  run stop
  is 0
}

# Only the scripts are killed when the new version has the name, and T3 Code and the node service run on.
update_first_stops_what_a_killed_one_left_running() {
  talked
  publish 2
  hold=renamed
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  until_true test -e "$test/update/held"
  hold=
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL $(naming "FOLDBOTS_TEST=$test")
  rm "$test/update/held"
  [ -n "$(pieces)" ] || die "nothing runs on, so this proves nothing"
  run update --yes
  is 0
  hides "Going back"
  says "It runs"
  all_run
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# The published history was written again. Neither `update` nor `setup` goes on from there, and what they say
# to do works.
update_and_setup_say_what_is_left_when_the_history_is_another() {
  talked
  own_git -C "$at/tree" checkout -q --orphan again
  publish 2
  run update --yes
  is 1
  says "loses every conversation"
  hides "git pull"
  run stop
  is 0
  own_git -C "$at/checkout" fetch -q
  own_git -C "$at/checkout" reset -q --hard origin/main
  run setup
  is 1
  [[ "$said" == *"first-bot.sh update"*"loses every conversation"* ]] || die "it does not say first what keeps the conversations"
  # A new clone does not know the other history, so there is more that it could be.
  own_git clone -q --no-local "$at/published" "$at/cloned"
  script="$at/cloned/scripts/first-bot.sh"
  run setup
  is 1
  says "cannot tell"
  says "loses every conversation"
  run clean --yes
  is 0
  run setup
  is 0
  run start
  is 0
  page_says '{"version":"2","said":[],"devices":[]}'
  run stop
  is 0
}

# The folder has a commit of the owner's own, from before the update.
setup_over_a_commit_of_the_owner_says_what_keeps_the_conversations() {
  talked
  publish 2
  run update --yes
  is 0
  run stop
  is 0
  echo mine >"$at/checkout/mine"
  own_git -C "$at/checkout" add mine
  own_git -C "$at/checkout" commit -q -m "the owner's"
  own_git -C "$at/checkout" fetch -q
  run setup
  is 1
  says "do not come one after the other"
  [[ "$said" == *"first-bot.sh update"*"git pull --rebase"*"loses every conversation"* ]] || die "it does not say first what keeps the conversations"
  # Each way that it says works.
  run update --yes
  is 0
  says "You have the newest version"
  own_git -C "$at/checkout" pull -q --rebase
  run setup
  is 0
  run start
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# The test is of a commit that only another clone has.
setup_over_a_commit_of_another_clone_says_where_to_go_on() {
  versions
  local here="$script"
  own_git clone -q "$at/published" "$at/other"
  echo mine >"$at/other/mine"
  own_git -C "$at/other" add mine
  own_git -C "$at/other" commit -q -m "the owner's"
  script="$at/other/scripts/first-bot.sh"
  run setup
  is 0
  echo "a message of the owner" >"$test/v/1/central/said"
  publish 2
  script="$here"
  own_git -C "$at/checkout" pull -q
  run setup
  is 1
  says "cannot tell"
  says "run setup from the folder that has it"
  run update --yes
  is 1
  says "does not come after the one that runs"
  script="$at/other/scripts/first-bot.sh"
  run setup
  is 0
  run start
  is 0
  page_says '{"version":"1","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

# A version that was set up from a folder with no git: nobody knows what comes after it. An update goes on
# from it, once it has an address.
setup_over_a_version_of_no_git_says_what_works() {
  versions
  mv "$at/checkout/.git" "$at/away"
  with_no_address() {
    code=0
    said="$(as_owner FOLDBOTS_TEST_SOURCE= "$script" setup 2>&1 </dev/null)" || code=$?
    printf '$ setup (%s)\n%s\n' "$code" "$said"
  }
  with_no_address
  is 0
  echo "a message of the owner" >"$test/v/1/central/said"
  # The same folder, which says no more than before, and then a folder that git knows.
  with_no_address
  is 1
  says "address="
  hides "git pull"
  mv "$at/away" "$at/checkout/.git"
  with_no_address
  is 1
  says "address="
  [ "$(cd "$test/v" && echo *)" = 1 ] || die "a version was made"
  publish 2
  sed -i "s#^address=.*#address=$at/published#" "$test/update/from"
  run setup
  is 1
  says "update"
  hides "address="
  run update --yes
  is 0
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
  own_git -C "$at/checkout" pull -q
  run setup
  is 0
}

# git takes no path with a colon for the folder where it is to stop looking.
setup_in_a_path_with_a_colon_takes_nothing_from_a_repository_above() {
  versions
  own_git -C "$at" init -q
  own_git -C "$at" remote add origin https://git.example/settings.git
  mkdir "$at/with:colon"
  mv "$at/checkout" "$at/with:colon/"
  rm -rf "$at/with:colon/checkout/.git"
  script="$at/with:colon/checkout/scripts/first-bot.sh"
  code=0
  said="$(as_owner FOLDBOTS_TEST_SOURCE= "$script" setup 2>&1 </dev/null)" || code=$?
  is 0
  [ -z "$(sed -n 's/^address=//p' "$test/update/from")" ] || die "it took the address of the repository above"
}

# --- The address that other devices call ------------------------------------------------------------

OUTSIDE=https://machine.example-tailnet.ts.net
# What version $1 has as its address. It has to be JSON still.
address_of_version() {
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e 'console.log(JSON.parse(require("fs").readFileSync(process.argv[1])).address ?? "none")' "$test/v/$1/central.json"
}
has_address() { [ "$(address_of_version "$1")" = "$2" ] || die "version $1 has the address $(address_of_version "$1"), and not $2"; }
# As an owner put one in before the script had a word for it: a line of their own, and no answer that is kept.
by_hand() {
  sed -i "s#^{\$#{\n  \"address\": \"$2\",#" "$test/v/$1/central.json"
  sed -i '/^outside_address=/d' "$test/made-by-first-bot"
}
# Whether what was said has a link for each: this computer's last, and the other device's at $1, with one code.
two_links() {
  local last code
  last="$(tail -n 1 <<<"$said")"
  [[ "$last" =~ ^ready:\ http://127\.0\.0\.1:$page/pair#[A-Za-z0-9_-]{22}$ ]] || die "the last line is no link"
  code="${last#*#}"
  says "$1/pair#$code"
  [ "$(grep -c '/pair#' <<<"$said")" = 2 ] || die "there are not two links"
  says "On another device"
  hides "ssh -L"
}
one_link() {
  [[ "$(tail -n 1 <<<"$said")" = "ready: http://127.0.0.1:$page/pair#"* ]] || die "the last line is no link"
  [ "$(grep -c '/pair#' <<<"$said")" = 1 ] || die "there is not one link"
  says "ssh -L"
}

an_address_is_set_shown_and_dropped() {
  talked
  # A line of the owner's stays.
  sed -i 's/^  "engine": {$/&\n    "asksFirst": ["lia"],/' "$test/v/1/central.json"
  local others of_server before wrong
  others="$(pid engine) $(pid node) $(pid updater)" of_server="$(pid server)"
  run address
  is 0
  says "no address"
  before="$(cat "$test/v/1/central.json" "$test/made-by-first-bot")"
  for wrong in machine.example-tailnet.ts.net http://machine.example-tailnet.ts.net "$OUTSIDE/" "$OUTSIDE/path" "$OUTSIDE?a=1" "$OUTSIDE#a" \
    https://me@machine.example-tailnet.ts.net https://Machine.example-tailnet.ts.net https://machine "$OUTSIDE:443" "$OUTSIDE:0" \
    "$OUTSIDE:08443" "$OUTSIDE:65536" "$OUTSIDE:" https://100.64.0.1 'https://[::1]' https://machine..ts.net "$OUTSIDE." "$OUTSIDE\"" "$OUTSIDE"$'\n' \
    "https://$(printf 'a%.0s' {1..260}).net"; do
    run address "$wrong"
    is 1
    says "Write https://"
  done
  run address "$OUTSIDE" more
  is 2
  [ "$before" = "$(cat "$test/v/1/central.json" "$test/made-by-first-bot")" ] || die "a wrong address changed a file"
  [ "$(pid server)" = "$of_server" ] || die "a wrong address started the service again"
  run address "$OUTSIDE:8443"
  is 0
  has_address 1 "$OUTSIDE:8443"
  grep -qxF "outside_address=$OUTSIDE:8443" "$test/made-by-first-bot" || die "it is not kept with the other answers"
  grep -qF '"asksFirst": ["lia"],' "$test/v/1/central.json" || die "the owner's line is gone"
  [ "$(mode "$test/v/1/central.json")" = 600 ] || die "central.json is open"
  [ "$others" = "$(pid engine) $(pid node) $(pid updater)" ] || die "more than the page's service started again"
  [ "$(pid server)" != "$of_server" ] || die "the page's service did not start again"
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run address
  is 0
  says "$OUTSIDE:8443"
  run link
  is 0
  two_links "$OUTSIDE:8443"
  # A link is a secret, at whatever address.
  run status
  hides MadeUpCode
  ! grep -rqF MadeUpCode "$test" || die "a link is in a file"
  # shellcheck disable=SC2062 # The path is a file to read, not the pattern.
  [ -z "$(grep -laF -f "$at/orders/code" /proc/[0-9]*/cmdline 2>/dev/null || true)" ] || die "a link is on a command line"
  # Another in its place, and then none.
  run address "$OUTSIDE"
  is 0
  has_address 1 "$OUTSIDE"
  run address none
  is 0
  has_address 1 none
  [ -z "$(sed -n 's/^outside_address=//p' "$test/made-by-first-bot")" ] || die "it is still kept"
  run link
  is 0
  one_link
  # With nothing running it starts nothing, and counts from the next start on.
  run stop
  is 0
  run address "$OUTSIDE:8443"
  is 0
  says "next start"
  [ -z "$(pieces)" ] || die "it started something"
  run start
  is 0
  two_links "$OUTSIDE:8443"
  run stop
  is 0
}

# A line that an owner wrote can be anywhere in the file.
an_address_put_in_by_hand_can_be_dropped() {
  versions
  run setup
  is 0
  local line how
  # The path of the project can hold a byte that is no text, and no answer may be lost for that.
  LC_ALL=C sed -i 's/^project=.*/project=\xff/' "$test/made-by-first-bot"
  line="\"address\" : \"$OUTSIDE\""
  for how in "s#^  \"space\"#  $line,\n&#" "s#^{\$#{ $line,#" "s#^  \"engine\": {#  $line,&#" "s#^}\$#, $line\n}#"; do
    sed -i "$how" "$test/v/1/central.json"
    has_address 1 "$OUTSIDE"
    run address
    says "$OUTSIDE"
    run address none
    is 0
    has_address 1 none
    # shellcheck disable=SC2016 # It is JavaScript.
    "$node" -e 'if (Object.keys(JSON.parse(require("fs").readFileSync(process.argv[1]))).length !== 8) process.exit(1)' "$test/v/1/central.json" ||
      die "something else went with it"
    [ "$(sed -n 's/^project=//p' "$test/made-by-first-bot")" = $'\xff' ] || die "an answer of setup is lost"
  done
}

update_and_back_keep_the_address() {
  talked
  by_hand 1 "$OUTSIDE:8443"
  run restart-server
  is 0
  publish 2
  run update --yes
  is 0
  has_address 2 "$OUTSIDE:8443"
  grep -qxF "outside_address=$OUTSIDE:8443" "$test/made-by-first-bot" || die "it is not kept with the other answers"
  run link
  is 0
  two_links "$OUTSIDE:8443"
  # By the app's button, whose updater has nothing of the owner's environment.
  run address "$OUTSIDE"
  is 0
  publish 3
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  has_address 3 "$OUTSIDE"
  # Version 2 had another one when it stopped.
  has_address 2 "$OUTSIDE"
  run address "$OUTSIDE:10000"
  is 0
  run back --yes
  is 0
  [ "$(number)" = 2 ] || die "the version is $(number)"
  has_address 2 "$OUTSIDE:10000"
  two_links "$OUTSIDE:10000"
  # What was closed since stays closed.
  run update --yes
  is 0
  run address none
  is 0
  run back --yes
  is 0
  has_address 2 none
  one_link
  run stop
  is 0
}

setup_again_keeps_the_address() {
  versions
  run setup
  is 0
  by_hand 1 "$OUTSIDE"
  run setup
  is 0
  has_address 2 "$OUTSIDE"
  # With no version left, the answer that was kept is all there is.
  rm -r "$test/v" "$test/current"
  run setup
  is 0
  has_address "$(number)" "$OUTSIDE"
}

# The checkout can be newer than what runs, whose own script has no such command.
an_address_for_a_version_from_before_it_says_what_to_do() {
  versions
  run setup
  is 0
  sed -i 's/outside_address/of_a_later_version/g' "$test/v/1/first-bot.sh"
  run address "$OUTSIDE"
  is 1
  says "first-bot.sh update"
  has_address 1 none
}

# --- Starting with the computer ----------------------------------------------------------------------

unit() { say_path="$at/home/.config/systemd/user/foldbots-first-bot.service"; printf '%s\n' "$say_path"; }
enabled() { [ -L "$at/home/.config/systemd/user/default.target.wants/foldbots-first-bot.service" ]; }

# What the user's systemd does when it starts: it runs what was enabled, with the unit's own words and an
# environment with nothing of a terminal's in it. What the unit says goes to $said, as to the journal.
boot() {
  local line environment=() command=() pipe=--ignore-signal=PIPE
  enabled || return 0
  ! grep -qxF 'IgnoreSIGPIPE=no' "$(unit)" || pipe=--default-signal=PIPE
  line="$(sed -n 's/^Environment=//p' "$(unit)")"
  eval "environment=($line)"
  line="$(sed -n 's/^ExecStart=//p' "$(unit)")"
  eval "command=($line)"
  code=0
  said="$(env -i --default-signal "$pipe" HOME="$at/home" PATH=/usr/bin:/bin "${environment[@]}" "${command[@]}" 2>&1 </dev/null)" || code=$?
  [ "$code" = 0 ] || touch "$at/orders/unit-failed"
  printf '$ boot (%s)\n%s\n' "$code" "$said"
}

# The power goes, and comes back: nothing runs, and the kernel has another number for this boot.
restart_computer() {
  all_gone
  rm -f "$at/orders/unit-failed"
  local file
  # Each of these says of which boot it is. The times of the files stay.
  for file in "$test/stopped" "$test/booted" "$test/started"; do
    [ ! -e "$file" ] || { echo "the boot before" >"$file.case" && touch -r "$file" "$file.case" && mv "$file.case" "$file"; }
  done
}

# Whether process $1 is deaf to a broken pipe.
deaf_to_pipes() {
  local ignored
  ignored="$(sed -n 's/^SigIgn:[[:space:]]*//p' "/proc/$1/status")"
  [ -n "$ignored" ] || die "no process $1"
  ((16#$ignored & 0x1000))
}
# Starts `$@` while the node service waits to be let go on, and keeps how it ends in $at/$1.code.
in_the_back() {
  local name="$1"
  shift
  (
    "$@"
    printf '%s\n' "$said" >"$at/$name.said"
    # Last: whoever waits for it reads what was said too.
    echo "$code" >"$at/$name.code"
  ) >/dev/null 2>&1 &
}

autostart_is_off_until_asked_for_and_can_be_undone() {
  run setup
  is 0
  run status
  says "Start with the computer: off."
  [ ! -e "$(unit)" ] || die "there is a unit that nobody asked for"
  run autostart
  is 0
  says "when you log in"
  says "loginctl enable-linger"
  enabled || die "it is not enabled"
  [ -z "$(pieces)" ] || die "it started something"
  grep -qxF 'Restart=no' "$(unit)" || die "a start that fails would go round"
  ! grep -rqF -e MADE-UP -e "$(cat "$at/orders/code")" "$(unit)" || die "a secret is in the unit"
  ! grep -q enable-linger "$at/orders/loginctl" || die "it ran enable-linger by itself"
  run status
  says "Start with the computer: on."
  says "loginctl enable-linger"
  touch "$at/orders/linger"
  run status
  says "Start with the computer: on."
  says "when this computer starts"
  hides enable-linger
  run autostart
  is 0
  says "when this computer starts"
  rm "$test/v/1/version"
  run autostart off
  is 0
  if [ -e "$(unit)" ] || enabled; then die "the unit stayed"; fi
  echo number=1 >"$test/v/1/version"
  run status
  says "Start with the computer: off."
}

autostart_starts_the_version_in_use_after_a_restart() {
  talked
  run autostart
  is 0
  publish 2
  run update --yes
  is 0
  restart_computer
  boot
  is 0
  page_says "{\"version\":\"2\",$all_of_it"
  hides "pair#"
  ! grep -qF -e "pair#" -e "$(cat "$at/orders/code")" "$test/logs/boot.log" || die "a link is in the log"
  all_run
  updater_runs || die "no updater"
  # The button of the app, with what the computer started.
  publish 3
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  page_says "{\"version\":\"3\",$all_of_it"
  run stop
  is 0
}

autostart_respects_a_stop_until_a_restart_or_a_start() {
  run setup
  is 0
  run autostart
  is 0
  run start
  is 0
  run stop
  is 0
  # A second login, with the computer on all along.
  boot
  is 0
  [ -z "$(pieces)" ] || die "it started what was stopped"
  restart_computer
  boot
  is 0
  all_run
  run stop
  is 0
  run start
  is 0
  all_gone
  boot
  is 0
  all_run
  run stop
  is 0
}

autostart_never_starts_two() {
  run setup
  is 0
  run autostart
  is 0
  run start
  is 0
  local before
  before="$(pids)"
  boot
  is 0
  [ "$(pids)" = "$before" ] || die "it started another"
  run stop
  is 0
}

autostart_that_fails_is_seen_in_status() {
  run setup
  is 0
  run autostart
  is 0
  touch "$at/orders/engine-fails"
  boot
  is 1
  hides "$(cat "$at/orders/pairing")"
  says "logs/boot.log"
  [ -z "$(pieces)" ] || die "something is left"
  run status
  says "the computer started it, it did not start"
  says "Did not start: T3 Code."
  hides "$(cat "$at/orders/pairing")"
}

autostart_on_a_computer_without_systemd_says_so() {
  run setup
  is 0
  touch "$at/orders/no-systemd"
  run autostart
  is 1
  [ "$said" = "This computer has no systemd for your user, so FoldBots cannot start by itself with it. Nothing was changed." ] || die "it says: $said"
  [ ! -e "$(unit)" ] || die "it wrote a unit"
  run status
  is 0
  says "no systemd for your user"
  run clean --yes
  is 0
}

clean_takes_away_the_unit_of_its_own_test_alone() {
  run setup
  is 0
  run autostart
  is 0
  local first="$test"
  test="$at/other"
  run setup
  is 0
  run status
  says "Start with the computer: off."
  says "$first"
  run autostart
  is 1
  says "$first"
  run autostart off
  run clean --yes
  is 0
  enabled || die "it took away the unit of another test"
  grep -qF "$first" "$(unit)" || die "the unit is not the first one's"
  test="$first"
  run clean --yes
  is 0
  if [ -e "$(unit)" ] || enabled; then die "the unit stayed"; fi
}

# The checkout can be newer than what runs, whose own script neither writes down a stop nor says if it is on.
autostart_for_a_version_from_before_it_says_what_to_do() {
  versions
  run setup
  is 0
  sed -i 's/^autostart()/of_a_later_version()/' "$test/v/1/first-bot.sh"
  run autostart
  is 1
  says "first-bot.sh update"
  [ ! -e "$(unit)" ] || die "it wrote a unit"
}

# The unit takes each character of a path as it is.
autostart_takes_a_folder_with_signs_in_its_name() {
  test="$at/a b%h\$c"
  run setup
  is 0
  run autostart
  is 0
  # shellcheck disable=SC2016 # They are the unit's own signs.
  grep -q '^Environment=.*/a b%%h\$c' "$(unit)" || die "systemd would read the folder of the test as another"
  # shellcheck disable=SC2016
  grep -q '^ExecStart=.*/a b%%h\$\$c/boot/' "$(unit)" || die "systemd would run another program"
  run status
  says "Start with the computer: on."
  run clean --yes
  is 0
  [ ! -e "$(unit)" ] || die "the unit stayed"
}

# T3 Code ran a program of the owner's, outside the walls. Each start would run it again.
autostart_starts_nothing_after_a_program_was_found_outside() {
  run setup
  is 0
  run autostart
  is 0
  touch "$at/orders/finds-claudeAgent"
  run start
  is 1
  [ -e "$test/update/outside" ] || die "there is no mark"
  rm "$at/orders/finds-claudeAgent" "$at/orders/engine-ran-with"
  restart_computer
  boot
  is 0
  [ ! -e "$at/orders/engine-ran-with" ] || die "it started T3 Code again"
  [ -e "$test/update/outside" ] || die "the mark is gone"
  says "outside the bot's walls"
  run status
  says "The computer does not start it"
  says "Nothing starts it again but you."
  run start
  is 0
  run status
  hides "The computer does not start it"
  run stop
  is 0
}

autostart_and_a_typed_start_wait_for_each_other() {
  run setup
  is 0
  run autostart
  is 0
  local first second
  for first in typed computer; do
    rm -f "$at"/{typed,computer}.{code,said} "$at/orders/node-began"
    touch "$at/orders/node-waits"
    if [ "$first" = typed ]; then second=computer; else second=typed; fi
    if [ "$first" = typed ]; then in_the_back typed run start; else in_the_back computer boot; fi
    until_true test -s "$at/orders/node-began"
    if [ "$second" = typed ]; then in_the_back typed run start; else in_the_back computer boot; fi
    # Longer than a command waits for another one.
    sleep 8
    [ ! -e "$at/$second.code" ] || die "the second gave up: $(cat "$at/$second.said")"
    rm "$at/orders/node-waits"
    until_true test -s "$at/typed.code" -a -s "$at/computer.code"
    [ "$(cat "$at/computer.code")" = 0 ] || die "the unit failed: $(cat "$at/computer.said")"
    if [ "$first" = typed ]; then
      [ "$(cat "$at/typed.code")" = 0 ] || die "the typed one failed"
    else
      grep -qF "is running already" "$at/typed.said" || die "the typed one says: $(cat "$at/typed.said")"
    fi
    all_run
    run stop
    is 0
    rm "$test/stopped"
  done
}

autostart_that_is_stopped_while_it_starts_is_no_failure() {
  run setup
  is 0
  run autostart
  is 0
  touch "$at/orders/node-waits"
  in_the_back computer boot
  until_true test -s "$at/orders/node-began"
  run stop
  is 0
  until_true test -s "$at/computer.code"
  [ "$(cat "$at/computer.code")" = 0 ] || die "the unit failed: $(cat "$at/computer.said")"
  grep -qF "was stopped while it started" "$at/computer.said" || die "it says: $(cat "$at/computer.said")"
  [ -z "$(pieces)" ] || die "something is left"
}

autostart_is_turned_off_by_a_back_to_a_version_without_it() {
  talked
  run autostart
  is 0
  publish 2
  run update --yes
  is 0
  sed -i 's/^autostart()/of_a_later_version()/' "$test/v/1/first-bot.sh"
  run back --yes
  is 0
  says "does not start by itself any more"
  if [ -e "$(unit)" ] || enabled; then die "the unit stayed"; fi
  run stop
  is 0
}

# A back to a version that knows it leaves it on.
autostart_stays_on_through_a_back_to_a_version_with_it() {
  talked
  run autostart
  is 0
  publish 2
  run update --yes
  is 0
  run back --yes
  is 0
  enabled || die "it was turned off"
  run stop
  is 0
}

autostart_with_nothing_to_run_is_not_on() {
  run setup
  is 0
  run autostart
  is 0
  rm "$test/boot/first-bot.sh"
  run status
  says "Start with the computer: off."
  run setup
  is 0
  if [ -e "$(unit)" ] || enabled; then die "the old unit stayed"; fi
  run autostart
  is 0
  rm -rf "$test"
  run autostart off
  is 0
  if [ -e "$(unit)" ] || enabled; then die "the unit stayed with no folder"; fi
}

# The folder can be on a disk that is mounted only later: systemd then skips the unit, with no word.
autostart_that_the_computer_skipped_is_said_in_status() {
  run setup
  is 0
  run autostart
  is 0
  run status
  hides "did not start it"
  restart_computer
  run status
  says "Start with the computer: on."
  says "The computer did not start it since it started."
  run start
  is 0
  run status
  hides "did not start it"
  run stop
  is 0
}

autostart_that_failed_is_old_news_after_a_good_start() {
  run setup
  is 0
  run autostart
  is 0
  touch "$at/orders/engine-fails"
  boot
  is 1
  run status
  says "it did not start"
  rm "$at/orders/engine-fails"
  run start
  is 0
  run status
  hides "it did not start"
  run stop
  is 0
}

autostart_on_a_full_disk_says_so() {
  run setup
  is 0
  run autostart
  is 0
  ln -sfn /dev/full "$test/logs/boot.log"
  boot
  is 0
  says "Is the disk full?"
  all_run
  run stop
  is 0
  rm "$test/stopped"
  touch "$at/orders/engine-fails"
  boot
  is 1
  says "Is the disk full?"
}

# systemd would hand down to the bot and all it runs that a broken pipe is no end.
autostart_leaves_a_broken_pipe_as_a_terminal_does() {
  run setup
  is 0
  run autostart
  is 0
  boot
  is 0
  until_true updater_runs
  ! deaf_to_pipes "$(pid updater)" || die "what the computer starts is deaf to a broken pipe"
  run stop
  is 0
}

# --- No wall -----------------------------------------------------------------------------------------

NO_WALL="can do on this computer what your user can"
# Whether version $1 has no wall, by its own file.
open_wide() { grep -qxF '  "wall": "none",' "$test/v/$1/node.json" && ! grep -qE 'upstream"|bwrap|jail-entry|claude-login-in-jail' "$test/v/$1/node.json"; }
walled() { ! grep -q '"wall"' "$test/v/$1/node.json" && grep -q /usr/bin/bwrap "$test/v/$1/node.json"; }

setup_with_no_wall_says_what_it_means_and_needs_a_yes() {
  local answer
  run setup --no-wall
  is 1
  says "$NO_WALL"
  says "setup --no-wall --yes"
  says "sudo"
  says "Even if you tell a bot to ask first, it does not ask for what your own Claude Code settings already allow."
  [ ! -e "$test" ] || die "it made the folder without a yes"
  for answer in no ''; do
    at_a_terminal setup --no-wall
    answered "$answer"
    is 1
    says "Nothing was done"
    [ ! -e "$test" ] || die "it made the folder after \"$answer\""
  done
  # Enter for each of the three that it asks then.
  at_a_terminal setup --no-wall
  answered $'yes\n\n\n'
  is 0
  open_wide 1 || die "a yes did nothing"
}

setup_takes_no_wall_from_its_variable_too() {
  local word
  for word in maybe none true; do
    code=0
    said="$(as_owner FOLDBOTS_TEST_NO_WALL="$word" "$script" setup --yes 2>&1 </dev/null)" || code=$?
    is 1
    says FOLDBOTS_TEST_NO_WALL
    [ ! -e "$test" ] || die "it made the folder with \"$word\""
  done
  code=0
  said="$(as_owner FOLDBOTS_TEST_NO_WALL=0 "$script" setup --yes 2>&1 </dev/null)" || code=$?
  is 0
  walled 1 || die "a no took the wall away"
  run clean --yes
  is 0
  code=0
  said="$(as_owner FOLDBOTS_TEST_NO_WALL=1 "$script" setup --yes 2>&1 </dev/null)" || code=$?
  is 0
  says "$NO_WALL"
  open_wide 1 || die "the variable did nothing"
}

setup_has_a_wall_by_default() {
  run setup --yes
  is 0
  hides "$NO_WALL"
  walled 1 || die "there is no wall"
  run status
  hides "No wall"
}

# All that the bot is given, whole. Its environment is what the owner's terminal has, by a closed list: neither
# their model server nor their private word is on it.
setup_with_no_wall_gives_the_bot_what_the_owner_has() {
  code=0
  said="$(as_owner LC_ALL=pt_BR.UTF-8 SSH_AUTH_SOCK=/made/up "$script" setup --no-wall --yes 2>&1 </dev/null)" || code=$?
  is 0
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const [test, home, engine, path] = process.argv.slice(1), at = `${test}/bots/lia`, one = `${test}/v/1`;
    const file = JSON.parse(require("fs").readFileSync(`${one}/node.json`));
    const env = [["PATH", path], ["LANG", "C.UTF-8"], ["LC_ALL", "pt_BR.UTF-8"], ["SSH_AUTH_SOCK", "/made/up"]];
    const launch = { home, env, provider: `${test}/claude/claude`, label: test };
    require("assert").deepStrictEqual(file, {
      format: 1, run: `${test}/run`, launcher: `${one}/bin/foldbots-launch`, policy: `${one}/policy.json`, wall: "none",
      bots: [{ id: "lia", provider: "claude-code", socket_dir: `${at}/exit`, launch: { project: `${at}/project`, private: `${at}/private`, state: `${at}/state`, ...launch } }],
      app: { home: `${test}/app`, never: file.app?.never, not_searched: [], models: { strongest: "claude-opus-5-6", fastest: "claude-sonnet-5-6" }, bot: { provider: "claude-code", launch } },
      engine: { endpoint: `http://127.0.0.1:${engine}`, session: `${test}/keys/engine-node`, cli: `${one}/bin/t3`, base_dir: `${one}/engine`, model: "claude-opus-5-6" },
    })' "$test" "$at/home" "$engine" "$at/path:$at/path/system:/usr/bin:/bin" || die "the bot is given something else"
  forbids 1 "$test" || die "a bot made in the app may have the test folder"
  ! grep -rqF -e MADE-UP-LOGIN -e MADE-UP-word "$test" || die "the login or the owner's own word was copied"
  # Another account's login is named, and no more than that.
  run clean --yes
  is 0
  mv "$at/home/.claude" "$at/home/.claude-work"
  run setup --no-wall --yes --login "$at/home/.claude-work"
  is 0
  [ "$(grep -cF "\"claude_config_dir\": \"$at/home/.claude-work\"" "$test/v/1/node.json")" = 2 ] || die "it does not name the other login"
}

# A computer where nobody may make a namespace, as one whose AppArmor forbids it.
setup_with_no_wall_needs_nothing_that_a_wall_does() {
  local own="$at/home"
  printf '#!/bin/bash\necho "unshare: Operation not permitted" >&2\nexit 1\n' >"$at/path/unshare"
  chmod 755 "$at/path/unshare"
  # shellcheck disable=SC2016 # They are the startup file's own words.
  printf 'exec -a left-by-the-shell-%s sleep 300 &\nPATH="$HOME/flutter/bin:$PATH"\n' "$page" >"$own/.bashrc"
  run setup --yes
  is 1
  says "user namespaces"
  says "--no-wall"
  [ ! -e "$test" ] || die "a computer with no walls got a test"
  run setup --no-wall --yes
  is 0
  open_wide 1 || die "it is not set up"
  forbids 1 "$own/flutter/bin" || die "it did not ask the shell"
  takes_bots 1 || die "the app makes no bots"
  [ -z "$(naming "left-by-the-shell-$page")" ] || die "what a startup file began still runs"
}

# A computer that lets bubblewrap start and refuses the mount that the launcher makes in it, as Ubuntu's AppArmor
# does. The namespaces alone tell nothing of that.
setup_finds_a_wall_that_cannot_mount() {
  run setup --yes
  is 0
  local launchers
  launchers="$(sed -n '/^const NAMESPACE/,/^];/p' "$root/crates/launch/src/run.rs" | sed -n 's/^ *"\(.*\)",$/\1/p')"
  [ "$(cat "$at/bwrap.asked")" = "$launchers"$'\nunshare\n-m\ntrue' ] || die "it does not try what the launcher does: $(cat "$at/bwrap.asked")"
  run clean --yes
  is 0
  printf '#!/bin/sh\necho "unshare: unshare failed: Operation not permitted" >&2\nexit 1\n' >"$at/bwrap"
  run setup --yes
  is 1
  says "AppArmor"
  says "unshare failed: Operation not permitted"
  says "setup --no-wall"
  hides "Ready"
  [ ! -e "$test" ] || die "a computer whose wall cannot start got a test"
  run setup --no-wall --yes
  is 0
}

# What a bot is left without a word is what nobody can look for.
setup_with_no_wall_refuses_an_environment_it_cannot_hand_on() {
  local long
  long="$(printf '/a%.0s' $(seq 2100))"
  refuses() {
    code=0
    said="$(as_owner "$1" "$script" setup --no-wall --yes 2>&1 </dev/null)" || code=$?
    is 1
    says "$2"
    [ ! -e "$test" ] || die "it made the folder"
  }
  refuses PATH="$at/path:$at/path/system:/usr/bin:/bin:$long" "Your PATH is longer"
  refuses TZ=$'a\nb' "Your TZ has"
  refuses TZ=$'a\xff' "Your TZ has"
}

# A conversation goes on where its bot can still find it, and that is another place with a wall.
setup_does_not_take_the_wall_from_a_test_that_has_one() {
  run setup
  is 0
  local before
  before="$(cat "$test/made-by-first-bot" "$test/v/1/node.json")"
  run setup --no-wall --yes
  is 1
  says "clean"
  [ "$before" = "$(cat "$test/made-by-first-bot" "$test/v/1/node.json")" ] && [ "$(ls "$test/v")" = 1 ] || die "it changed something"
  walled 1 || die "the wall is gone"
}

no_wall_is_kept() {
  open_wide "$1" || die "version $1 has a wall, or half of one"
  run status
  is 0
  [ "$(grep -c "$NO_WALL" <<<"$said")" = 1 ] || die "status does not say it in one line"
}

update_back_and_setup_keep_no_wall() {
  versions
  run setup --no-wall --yes
  is 0
  no_wall_is_kept 1
  run start
  is 0
  publish 2
  # A session of a bot has the owner's home, so its label is what tells that it is one.
  (exec setsid env -i HOME="$at/home" FOLDBOTS_LAUNCH_LABEL="$test" "$node" "$root/scripts/first-bot-stand-in.mjs" session "$at/orders") &
  local bot=$!
  until_true grep -qx session "$at/orders/session"
  run update --yes
  is 0
  says "The bot is at work"
  ! runs "$bot" || die "the bot of the old version still works"
  no_wall_is_kept 2
  run back --yes
  is 0
  no_wall_is_kept 1
  run stop
  is 0
  own_git -C "$at/checkout" pull -q
  run setup
  is 0
  says "$NO_WALL"
  no_wall_is_kept 3
}

stop_ends_a_session_with_no_wall() {
  run setup --no-wall --yes
  is 0
  run start
  is 0
  local one
  (exec setsid env -i HOME="$at/home" FOLDBOTS_LAUNCH_LABEL="$test" "$node" "$root/scripts/first-bot-stand-in.mjs" stubborn "$at/orders") &
  one=$!
  until_true grep -qx stubborn "$at/orders/session"
  run stop
  is 0
  # What a bot started as root is not to be seen from here, so nothing is claimed of it.
  hides "no process and no mount"
  says "Stopped: no process of yours that can be seen from here, and no mount of the test, is left."
  says "What a bot started with sudo, whoever it runs as,"
  ! runs "$one" || die "a part of the session still runs"
}

# Has the disk of a case watched. `gnusync` writes down what it was asked to put there, as it was at that moment.
# `mv` writes down each name that it gives, and `early` before it for what was not on the disk by then: a power
# cut could leave that name with nothing in it. A log, a name for a moment, and what is to be deleted may be so.
watch_disk() {
  : >"$at/orders/disk"
  printf '#!/bin/bash\ndisk=%q\n' "$at/orders/disk" | tee "$at/path/gnusync" >"$at/path/mv"
  cat >>"$at/path/gnusync" <<'SYNC'
[ "$1" = -- ] && shift && [ "$#" -gt 0 ] || exit 1
for one; do
  [ -e "$one" ] || exit 1
  printf 'disk %s\n' "$one"
  [ ! -f "$one" ] || stat -c 'whole %d:%i %s %y' -- "$one"
done >>"$disk"
SYNC
  cat >>"$at/path/mv" <<'MV'
from="${*: -2:1}" to="${*: -1}" looked=()
case "$to" in
  *.new | *.asked | *.before | *.old) exec /usr/bin/mv "$@" ;;
  # The file `version` makes a version of its folder, so all of that counts then, and none of it before.
  */v/*/version) looked=("${to%/*}") ;;
  */v/*/*) [ -e "${to%"${to#*/v/*/}"}version" ] && looked=("$from") ;;
  *) looked=("$from") ;;
esac
[ "${#looked[@]}" = 0 ] || while IFS= read -r -d '' one; do
  grep -qxF -- "$(stat -c 'whole %d:%i %s %y' -- "$one")" "$disk" || printf 'early %s of %s\n' "$one" "$to" >>"$disk"
done < <(find "${looked[@]}" -type f -print0)
printf 'name %s\n' "$to" >>"$disk"
exec /usr/bin/mv "$@"
MV
  chmod 755 "$at/path/gnusync" "$at/path/mv"
}

# Whether the name $1 was given, and is on the disk itself: its folder was put there after.
is_kept() {
  awk -v name="name $1" -v folder="disk ${1%/*}" '$0 == name { given = 1; kept = 0 } $0 == folder { kept = given } END { exit !kept }' \
    "$at/orders/disk" || die "a power cut could take away $1"
}

nothing_early() { ! grep '^early ' "$at/orders/disk" || die "a power cut after \`$1\` could leave these with nothing in them"; }

setup_and_all_after_it_put_a_file_on_the_disk_before_its_name() {
  versions
  watch_disk
  run setup --no-wall --yes
  is 0
  nothing_early setup
  is_kept "$test/made-by-first-bot"
  is_kept "$test/owner-env"
  is_kept "$test/bots/lia/project"
  is_kept "$test/v/1/version"
  is_kept "$test/current"
  run start
  is 0
  nothing_early start
  : >"$at/orders/disk"
  run address "$OUTSIDE"
  is 0
  nothing_early address
  is_kept "$test/made-by-first-bot"
  is_kept "$test/v/1/central.json"
  run autostart
  is 0
  nothing_early autostart
  is_kept "$test/boot/first-bot.sh"
  is_kept "$(unit)"
  publish 2
  run update --yes
  is 0
  nothing_early update
  is_kept "$test/current"
  run back --yes
  is 0
  nothing_early back
  run stop
  is 0
  nothing_early stop
}

autostart_keeps_no_wall() {
  run setup --no-wall --yes
  is 0
  run autostart
  is 0
  boot
  is 0
  all_run
  no_wall_is_kept 1
  run stop
  is 0
}

# Neither a flag or a variable of another command, nor what the app's service writes for the updater.
update_takes_no_wall_away_whoever_asks() {
  talked
  local command
  for command in start update back autostart status; do
    run "$command" --no-wall
    is 2
  done
  publish 2
  printf 'format=1\nnumber=1\nword=look\nwall=none\n' >"$test/update/asked.new"
  chmod 600 "$test/update/asked.new"
  mv "$test/update/asked.new" "$test/update/asked"
  code=0
  said="$(as_owner FOLDBOTS_TEST_NO_WALL=1 "$script" update --yes 2>&1 </dev/null)" || code=$?
  is 0
  walled 2 || die "an update took the wall away"
  ! grep -q '^wall=none' "$test/made-by-first-bot" || die "it wrote down what nobody chose at setup"
  run stop
  is 0
}

# --- All of them, many at once ---------------------------------------------------------------------

# shellcheck source=scripts/first-bot-updater-cases.sh
source scripts/first-bot-updater-cases.sh
cases="$(declare -F | sed -n 's/^declare -f //p' | grep -E '^(setup|an?|autostart|stop|start|status|clean|update|back|updater)_' | grep -vxE 'stop_tests|clean_lab|updater_runs' || true)"
# All the cases, or those that are named.
wanted="$*"
hold_ports "$LAB/ports" &
holder=$!
until [ -s "$LAB/ports" ]; do
  kill -0 "$holder" 2>/dev/null || { echo "this computer has no five hundred free ports in a row" >&2; exit 1; }
  sleep 0.05
done
ports="$(cat "$LAB/ports")"
made_up_claude "$LAB/claude"
declare -A running=()
# How many go at once. A case mostly waits. But with all of them on the four cores of a small computer each is so
# slow that what the script itself waits for comes too late. And no more than those four cores take, however
# many there are: a big computer has other work, and all the cases at once took 27 minutes on a full one.
most=$(($(nproc) * 8))
[ "$most" -le 32 ] || most=32
most="${FOLDBOTS_FIRST_BOT_CASES_AT_ONCE:-$most}"
[[ "$most" =~ ^[1-9][0-9]{0,2}$ ]] ||
  { echo "FOLDBOTS_FIRST_BOT_CASES_AT_ONCE is a number from 1 to 999, not '${most}'" >&2; exit 2; }
for case in $cases; do
  [ -z "$wanted" ] || [[ " $wanted " = *" $case "* ]] || continue
  # One more is there: it holds the ports.
  while [ "$(jobs -pr | wc -l)" -gt "$most" ]; do sleep 0.2; done
  (
    trap - EXIT INT TERM
    lab "$case" "${#running[@]}"
    "$case"
  ) >"$LAB/$case.txt" 2>&1 &
  running[$case]=$!
done
[ "${#running[@]}" -lt 250 ] || { echo "there are more cases than ports for them" >&2; exit 1; }
[ "${#running[@]}" -gt 0 ] || { echo "no case is called ${wanted}" >&2; exit 1; }
failed=0
for case in $cases; do
  [ -n "${running[$case]:-}" ] || continue
  if wait "${running[$case]}"; then
    echo "ok   $case"
  else
    failed=1
    echo "FAIL $case"
    sed 's/^/     /' "$LAB/$case.txt"
  fi
done
kill "$holder"
wait "$holder" 2>/dev/null || true
# What a case that failed left running is stopped by the guard, which then says so.
chmod -R u+rwX "$LAB" 2>/dev/null || true
find "$LAB" -mindepth 1 -delete
echo "${#running[@]} cases"
exit "$failed"
