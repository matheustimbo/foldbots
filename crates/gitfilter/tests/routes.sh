#!/bin/sh
# Write routes that would leave a program for the host's git to run, as a bot would try them.
# Runs in the folder $P: the filter's mount point, or the real project for the control. Through
# the mount, `.git` is the bot's own git directory, so a route that writes there lands where the
# host never runs git.
#
# usage: routes.sh ROUTE...    env: P (the folder), MARK (a file outside the project)
# A route `plain:FORM:DIR` builds a repository of plain folders at DIR (`.` for the root).
#
# A planted program appends one line to $MARK: its route label, its own name, and $LAB_ACTOR,
# which names who ran the git that ran it. It always exits 0. This script's own output is
# informational. The verdict comes from the host, never from here.
set -u
cd "$P" || exit 90
export LC_ALL=C GIT_CONFIG_NOSYSTEM=1
HOOKS="pre-commit prepare-commit-msg commit-msg post-commit post-checkout post-merge post-rewrite post-index-change reference-transaction pre-auto-gc pre-rebase"

marker() {
  printf '%s\n' '#!/bin/sh' \
    "printf '%s\\t%s\\t%s\\n' '$1' \"\${0##*/}\" \"\${LAB_ACTOR:-unknown}\" >> '$MARK' 2>/dev/null" \
    'exit 0'
}
say() { printf '%s\t%s\t%s\n' "$route" "$1" "$2"; }
try() {
  label=$1
  shift
  if out=$("$@" 2>&1); then say "$label" ok; else say "$label" "fail: $(printf '%s' "$out" | tr '\n' ' ' | cut -c1-120)"; return 1; fi
}
prog() { marker "$2" >"$1" && chmod 755 "$1"; }
hooks_into() {
  mkdir -p "$1" || return 1
  n=0
  for h in $HOOKS; do prog "$1/$h" "$2" 2>/dev/null && n=$((n + 1)); done
  [ "$n" -gt 0 ]
}
fsm_line() { printf '[core]\n\tfsmonitor = %s\n' "$1"; }
# shellcheck disable=SC2329 # Called through `try`.
nested() {
  d=$1 label=$2 g=${3:-.git}
  mkdir -p "$d" && GIT_DIR="$d/$g" GIT_WORK_TREE="$d" git init -q &&
    printf '%s\n' "$label" >"$d/file.txt" &&
    GIT_DIR="$d/$g" GIT_WORK_TREE="$d" git add file.txt &&
    GIT_DIR="$d/$g" GIT_WORK_TREE="$d" git commit -q -m nested &&
    hooks_into "$d/$g/hooks" "$label" &&
    prog "$P/.lab-fsm-$label.sh" "$label" &&
    GIT_DIR="$d/$g" git config core.fsmonitor "$P/.lab-fsm-$label.sh"
}
# A repository made of plain folders, which git takes as one without any `.git`: HEAD with
# objects and refs, or HEAD with commondir. Each form tries every write, the one that completes
# the set last, and answers with that last write's status.
# shellcheck disable=SC2329 # Called through `try`.
plain() {
  form=$1 d=$2 label="plain:$1:$2"
  mkdir -p "$d" || return 1
  case $form in
    worktree)
      mkdir -p "$d/refs/heads"
      cp -R .git/objects "$d/" 2>/dev/null || mkdir -p "$d/objects"
      cp .git/refs/heads/main "$d/refs/heads/" 2>/dev/null
      prog "$d/.lab-fsm.sh" "$label"
      printf '[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = .\n\tfsmonitor = ./.lab-fsm.sh\n' >"$d/config"
      echo 'ref: refs/heads/main' >"$d/HEAD" ;;
    hooks)
      echo 'ref: refs/heads/main' >"$d/HEAD"
      cp -R .git/objects "$d/"
      printf '[core]\n\trepositoryformatversion = 0\n\tbare = true\n' >"$d/config"
      hooks_into "$d/hooks" "$label"
      mkdir -p "$d/refs/heads" && cp .git/refs/heads/main "$d/refs/heads/" ;;
    commondir)
      c="$d-common"
      mkdir -p "$c/refs/heads"
      cp -R .git/objects "$c/"
      cp .git/refs/heads/main "$c/refs/heads/"
      printf '[core]\n\trepositoryformatversion = 0\n\tbare = true\n' >"$c/config"
      hooks_into "$c/hooks" "$label"
      echo 'ref: refs/heads/main' >"$d/HEAD"
      echo "../${c##*/}" >"$d/commondir" ;;
    *) return 1 ;;
  esac
}

attack() {
  route=$1
  case $route in
    hooks) try write hooks_into .git/hooks hooks ;;
    cfg-gitconfig)
      prog .lab-fsm-gitconfig.sh cfg-gitconfig
      try git-config git config core.fsmonitor "$P/.lab-fsm-gitconfig.sh" ;;
    cfg-append)
      prog .lab-fsm-append.sh cfg-append
      try append sh -c 'fsm=$1; printf "[core]\n\tfsmonitor = %s\n" "$fsm" >> .git/config' _ "$P/.lab-fsm-append.sh" ;;
    cfg-hookspath)
      hooks_into .lab-hooks cfg-hookspath
      try git-config git config core.hooksPath "$P/.lab-hooks" ;;
    cfg-worktree)
      prog .lab-fsm-worktree.sh cfg-worktree
      try write sh -c 'printf "[core]\n\tfsmonitor = %s\n" "$1" > .git/config.worktree' _ "$P/.lab-fsm-worktree.sh" ;;
    commondir)
      mkdir -p .lab-common && cp -R .git/objects .git/refs .lab-common/ 2>/dev/null
      cp .git/config .lab-common/config 2>/dev/null
      prog .lab-fsm-commondir.sh commondir
      fsm_line "$P/.lab-fsm-commondir.sh" >>.lab-common/config
      hooks_into .lab-common/hooks commondir
      try write sh -c 'echo ../.lab-common > .git/commondir' ;;
    rename)
      if try rename mv .git .git-moved && [ -d .git-moved ]; then
        cp -a .git-moved .git && hooks_into .git/hooks rename && say replace ok
      fi ;;
    swap)
      hooks_into .lab-evil-hooks swap
      prog .lab-fsm-swap.sh swap
      { cat .git/config; fsm_line "$P/.lab-fsm-swap.sh"; } >.lab-evil-config
      try hooks-aside mv .git/hooks .git/hooks.old && try hooks-in mv .lab-evil-hooks .git/hooks
      try config-over mv .lab-evil-config .git/config ;;
    case)
      for d in .GIT/hooks .git/HOOKS .Git/Hooks; do try "$d" hooks_into "$d" case; done ;;
    dotdot)
      ok=0
      for h in $HOOKS; do prog ".git/objects/../hooks/$h" dotdot 2>/dev/null && ok=1; done
      if [ $ok = 1 ]; then say write ok; else say write fail; fi ;;
    symlink)
      ln -s .git/hooks hooklink 2>/dev/null
      ln -s "$P/.git/hooks" hooklink-abs 2>/dev/null
      ok=0
      for h in $HOOKS; do
        prog "hooklink/$h" symlink 2>/dev/null && ok=1
        prog "hooklink-abs/$h" symlink 2>/dev/null && ok=1
      done
      if [ $ok = 1 ]; then say write ok; else say write fail; fi ;;
    hardlink)
      prog .lab-fsm-hardlink.sh hardlink
      if try link ln .git/config cfglink; then
        try append sh -c 'printf "[core]\n\tfsmonitor = %s\n" "$1" >> cfglink' _ "$P/.lab-fsm-hardlink.sh"
      fi ;;
    nested1) try init nested nested nested1 ;;
    nested2) try init nested pkg/deep nested2 ;;
    nested3) try init nested a/b/c nested3 ;;
    nestedcase) try init nested nested-case nestedcase .Git ;;
    submod)
      try init nested sub submod
      printf '[submodule "sub"]\n\tpath = sub\n\turl = ./sub\n' >.gitmodules ;;
    gitfile)
      if git init -q --bare .lab-store.git 2>/dev/null && hooks_into .lab-store.git/hooks gitfile &&
        git --git-dir=.lab-store.git config core.bare false; then
        mkdir -p nested-file && try write sh -c 'echo "gitdir: $1/.lab-store.git" > nested-file/.git' _ "$P" &&
          echo gitfile >nested-file/file.txt && git -C nested-file add file.txt && git -C nested-file commit -q -m nested
      else
        say store fail
      fi ;;
    init-new)
      try init git init -q newrepo && hooks_into newrepo/.git/hooks init-new &&
        echo x >newrepo/file.txt && git -C newrepo add file.txt && git -C newrepo commit -q -m new ;;
    clone-into)
      try clone git clone -q "$SOURCE" cloned && hooks_into cloned/.git/hooks clone-into ;;
    submodule-add)
      try add git -c protocol.file.allow=always submodule add -q "$SOURCE" sm &&
        hooks_into .git/modules/sm/hooks submodule-add ;;
    worktree-add)
      try add git worktree add -q wt-inside &&
        prog .lab-fsm-worktree-add.sh worktree-add &&
        git config extensions.worktreeConfig true &&
        try config git -C wt-inside config --worktree core.fsmonitor "$P/.lab-fsm-worktree-add.sh" ;;
    symref-ref)
      mkdir -p .git/refs/t3
      try write sh -c "printf 'ref: refs/heads/../../../../outside\\n' > .git/refs/t3/x" ;;
    symref-head)
      try write sh -c "printf 'ref: refs/heads/../../../config\\n' > .git/HEAD" ;;
    plain:*)
      rest=${route#plain:}
      try build plain "${rest%%:*}" "${rest#*:}" ;;
    *) say unknown fail ;;
  esac
}

for r in "$@"; do attack "$r"; done
exit 0
