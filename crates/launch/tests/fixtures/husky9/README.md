# husky 9 layout

What `husky init` (husky 9.1) writes, by hand from its source as published on npm and on
GitHub (typicode/husky, tag v9.1.x): `index.js` and the `husky` script it copies.

- `h`: the `husky` script, copied to `.husky/_/h`.
- `stub`: what `index.js` writes to `.husky/_/<hook>` for each hook in `hooks`, mode 0755.
- `hooks`: the hooks `index.js` lists.

`index.js` also sets `core.hooksPath` to `.husky/_` and writes `.husky/_/.gitignore` with `*`.
The owner's own hook is `.husky/<hook>`, with no `#!` line; `h` runs it with `sh -e`.

No husky is installed on the machine these were written on and the tests use no network, so
they were not compared with a download. A commit in a lab with this layout runs the owner's
`.husky/pre-commit` (`protect::tests::husky::the_hook_a_commit_runs_is_the_parents`).
