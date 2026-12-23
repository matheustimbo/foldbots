#!/usr/bin/env bash
# The checks of scripts/first-bot.sh itself, with stand-ins for the engine and the two services
# (scripts/first-bot-stand-in.mjs): what it refuses, what it keeps, what it prints and what it leaves.
# No bot runs and nothing is built, so it takes half a minute, most of it one case that waits as long
# as `stop` does. The whole path with the real programs is scripts/first-bot-rehearsal.sh. Each case
# has a folder and ports of its own, and all run at once.
# shellcheck disable=SC2329 # The cases are called by name.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# shellcheck source=scripts/leftovers.sh
source scripts/leftovers.sh

node="$(command -v node)" || { echo "this needs node. Run it with: mise run first-bot-check" >&2; exit 1; }
LAB="$(mktemp -d /var/tmp/foldbots-first-check.XXXXXX)"
guard first-bot-check

# --- What a case has -------------------------------------------------------------------------------

# A home with a made-up login, built programs that are stand-ins, and two ports. $1 names the case, and
# $2 its folder: a short one, since the script takes no path a socket has no room in.
lab() {
  at="$LAB/$2"
  test="$at/test"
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
  page=$((ports + 2 * $2)) engine=$((ports + 2 * $2 + 1))
}

# Finds a hundred ports for this run, and keeps them from another run of this check for as long as this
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
      const first = Math.floor(Math.random() * 200);
      for (let tried = 0; tried < 200; tried++) {
        const from = 12000 + 100 * ((first + tried) % 200);
        const held = await free(from + 99);
        if (!held) continue;
        const others = await Promise.all(Array.from({ length: 99 }, (_, at) => free(from + at)));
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

stand_in() {
  printf '#!/bin/bash\nexec %q %q %q %q "$@"\n' "$node" "$root/scripts/first-bot-stand-in.mjs" "$1" "$at/orders" >"$2"
  chmod 755 "$2"
}

# Runs a command with what a person has in the environment, and nothing of this one's. Two of the
# values are the owner's own, and no concern of the test: another model server, and a private word.
# Signals are as a terminal leaves them: under `nohup` this check is deaf to HUP, and so would the script be.
as_owner() {
  exec env -i --default-signal HOME="$at/home" PATH="$at/path:$at/path/system:/usr/bin:/bin" LANG=C.UTF-8 \
    ANTHROPIC_BASE_URL=http://127.0.0.1:9 OWNERS_OWN=MADE-UP-word FOLDBOTS_TEST="$test" FOLDBOTS_TEST_BUILT="$at/built" \
    FOLDBOTS_TEST_PAGE_PORT="$page" FOLDBOTS_TEST_ENGINE_PORT="$engine" "$@"
}

# The script as a person runs it, with no terminal. What it says goes to $said, how it ended to $code.
run() {
  code=0
  said="$(as_owner "$root/scripts/first-bot.sh" "$@" 2>&1 </dev/null)" || code=$?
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

# Waits two minutes at most, or $patience seconds, until the rest is true. It is so long for a computer
# that is very busy.
patience=120
until_true() {
  local until=$((SECONDS + patience))
  until "$@"; do
    [ "$SECONDS" -lt "$until" ] || die "waited in vain for: $*"
    sleep 0.05
  done
}
# What the script started in this case, and the script itself.
pieces() { naming "FOLDBOTS_FIRST_BOT=$test"; }
no_script() { [ -z "$(naming "FOLDBOTS_TEST=$test")" ]; }

# --- The cases --------------------------------------------------------------------------------------

setup_writes_a_private_folder_and_never_the_login() {
  run setup
  is 0
  says "start"
  [ "$(mode "$test")" = 700 ] || die "the folder is open"
  local file
  for file in node.json policy.json central.json; do
    [ "$(mode "$test/$file")" = 600 ] || die "$file is open"
    "$node" -e 'JSON.parse(require("fs").readFileSync(process.argv[1]))' "$test/$file" || die "$file is not JSON"
  done
  # All that the bot is given, whole: one thing more or less in either file is another bot.
  # shellcheck disable=SC2016 # It is JavaScript.
  "$node" -e '
    const [test, home, engine] = process.argv.slice(1), at = `${test}/bots/lia`;
    const same = (name, wanted) => require("assert").deepStrictEqual(JSON.parse(require("fs").readFileSync(`${test}/${name}`)), wanted);
    same("policy.json", { format: 1, revision: 1, bots: { lia: { launch_budget: 0, projects: {} } } });
    same("node.json", {
      format: 1, run: `${test}/run`, launcher: `${test}/bin/foldbots-launch`, policy: `${test}/policy.json`,
      upstream: { origin: "https://api.anthropic.com" },
      bots: [{
        id: "lia", provider: "claude-code", model_credential: "claude-login-in-jail", claude_config_dir: `${home}/.claude`, socket_dir: `${at}/exit`,
        launch: {
          project: `${at}/project`, private: `${at}/private`, state: `${at}/state`, home, read_only: [`${test}/claude`],
          env: [["HOME", `${at}/state`], ["LANG", "C.UTF-8"]], provider: `${test}/claude/claude`, protect: [".claude", ".mcp.json"], label: test,
          tools: { bwrap: "/usr/bin/bwrap", gitfilter: `${test}/bin/foldbots-gitfilter`, entry: `${test}/bin/jail-entry`, git: "/usr/bin/git" },
        },
      }],
      engine: { endpoint: `http://127.0.0.1:${engine}`, session: `${test}/keys/engine-node`, cli: `${test}/bin/t3`, base_dir: `${test}/engine`, model: "claude-opus-5-6" },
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
    const read = (name) => JSON.parse(require("fs").readFileSync(`${process.argv[1]}/${name}`));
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
  mkdir -p "$repo/scripts" "$repo/target/release" "$repo/apps/web"
  cp scripts/first-bot.sh "$repo/scripts/"
  cp -R "$at/built/web" "$repo/apps/web/dist"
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
  printf '#!/bin/bash\n[ "$*" = "run first-bot-build" ] || exit 1\nwhile read -r name; do echo new >"target/release/$name"; done <%q\n' \
    "$at/orders/made" >"$at/path/mise"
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
    [ "$(cat "$test/bin/$name")" = new ] || die "$name is of an older build"
  done
}

setup_refuses_a_program_its_build_did_not_make() {
  set_up_from_a_build foldbots-server
  is 1
  says "The build made no foldbots-server"
  [ ! -e "$test/bin/foldbots-server" ] || die "it took the one of an older build"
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
  grep -q '"name": "Nina"' "$test/central.json" || die "the name was lost"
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
  [ -e "$at/copy/node.json" ] || die "it deleted a copy"
  # Nor is a mark that is a link to one that says the right thing.
  test="$at/first"
  mv "$test/made-by-first-bot" "$at/mark"
  ln -s "$at/mark" "$test/made-by-first-bot"
  run clean --yes
  is 1
  [ -e "$test/node.json" ] || die "it took a link for its mark"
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
}

# Each piece is told to end before anything is killed, and then what a bot's session left. This waits
# as the script does, some 20 seconds.
stop_ends_all_of_a_session() {
  run setup
  is 0
  run start
  is 0
  local one session=()
  # The two parts of a session, by the home the launcher gives it. They outlive the engine.
  for one in session stubborn; do
    (exec setsid env -i HOME="$test/bots/lia/state" "$node" "$root/scripts/first-bot-stand-in.mjs" "$one" "$at/orders") &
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
        (as_owner script -qec "$root/scripts/first-bot.sh $command" /dev/null) </dev/null >/dev/null 2>&1 &
        one=$!
        until_true test -e "$at/orders/ended"
        kill -KILL "$one"
      else
        # shellcheck disable=SC2086 # The command and its flag.
        (as_owner "$root/scripts/first-bot.sh" $command) </dev/null 2>&1 | true &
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
  # The server, and the two commands that make the sessions.
  local wanted tool
  wanted="$(printf '{"PATH":"%s","HOME":"%s","SHELL":"%s"}' "$test/engine-tools/bin" "$test/engine-home" "$test/engine-tools/shell")"
  [ "$(cat "$at/orders/engine-ran-with")" = "$wanted"$'\n'"$wanted"$'\n'"$wanted" ] || die "it ran with something else: $(cat "$at/orders/engine-ran-with")"
  for tool in claude codex node npx; do [ ! -e "$test/engine-tools/bin/$tool" ] || die "$tool is within its reach"; done
  # What each of the two services may do there, the node's first.
  [ "$(cat "$at/orders/rights")" = "orchestration:read orchestration:operate settings:write providers:manage"$'\n'"orchestration:read orchestration:operate" ] ||
    die "a service has other rights: $(cat "$at/orders/rights")"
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
  [ "$(sort -u "$at/orders/server-home")" = "pair $test/central"$'\n'"serve $test/central" ] ||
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
        (as_owner script -qec "$root/scripts/first-bot.sh start" /dev/null) </dev/null >/dev/null 2>&1 &
        one=$!
        until_true test -e "$at/orders/node-began"
        [ -n "$(pieces)" ] || die "nothing runs yet"
        kill -KILL "$one"
        ;;
      TERM | HUP)
        (as_owner "$root/scripts/first-bot.sh" start) </dev/null >"$at/said" 2>&1 &
        one=$!
        until_true test -e "$at/orders/node-began"
        kill "-$how" "$one"
        ;;
      "nobody reads on")
        rm "$at/orders/node-is-slow"
        (as_owner "$root/scripts/first-bot.sh" start) </dev/null 2>&1 | head -n 1 &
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
  patience=120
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
  for one in engine-node engine-central; do
    [ "$(mode "$test/keys/$one")" = 600 ] || die "$one is open"
    [ "$(wc -l <"$test/keys/$one")" = 1 ] || die "$one is not one line"
  done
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
  # No secret is in a file but the two sessions, each in its own, nor on a command line.
  local found
  found="$(grep -rlE 'MADE-UP-|MadeUpCode' "$test" | sort | tr '\n' ' ')"
  [ "$found" = "$test/keys/engine-central $test/keys/engine-node " ] || die "a secret is in: $found"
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
  for one in "$of_engine" "$of_node" "$(pgrep -f "$test/central.json" || echo 0)"; do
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
  [ -z "$(naming "$test/engine")" ] || die "the engine still runs"
  # The same when what it says of it reaches nobody.
  (as_owner "$root/scripts/first-bot.sh" start) </dev/null >/dev/null 2>/dev/full || true
  [ -z "$(naming "$test/engine")" ] || die "the engine still runs, since the words had nowhere to go"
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

an_engine_that_finds_a_program_of_the_owner_is_stopped() {
  run setup
  is 0
  touch "$at/orders/finds-claudeAgent"
  run start
  is 1
  says "outside the bot's walls"
  says "does not prevent"
  [ -z "$(naming "$test/engine")" ] || die "the engine still runs"
}

clean_asks_and_deletes_only_its_own() {
  run setup
  is 0
  run start
  is 0
  run clean
  is 1
  says "--yes"
  [ -e "$test/node.json" ] || die "it deleted without a yes"
  mkdir "$at/outside"
  echo mine >"$at/outside/file"
  ln -s "$at/outside" "$test/bots/lia/project/way-out"
  mkdir -m 000 "$test/bots/lia/state/closed"
  run clean --yes
  is 0
  [ ! -e "$test" ] || die "it is still there"
  [ "$(cat "$at/outside/file")" = mine ] || die "it followed a link"
  run clean --yes
  is 1
}

# --- All of them, at once --------------------------------------------------------------------------

cases="$(declare -F | sed -n 's/^declare -f //p' | grep -E '^(setup|an?|stop|start|status|clean)_' | grep -vxE 'stop_tests|clean_lab' || true)"
wanted="${1:-}"
hold_ports "$LAB/ports" &
holder=$!
until [ -s "$LAB/ports" ]; do
  kill -0 "$holder" 2>/dev/null || { echo "this computer has no hundred free ports" >&2; exit 1; }
  sleep 0.05
done
ports="$(cat "$LAB/ports")"
made_up_claude "$LAB/claude"
declare -A running=()
for case in $cases; do
  [ -z "$wanted" ] || [ "$case" = "$wanted" ] || continue
  (
    trap - EXIT INT TERM
    lab "$case" "${#running[@]}"
    "$case"
  ) >"$LAB/$case.txt" 2>&1 &
  running[$case]=$!
done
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
