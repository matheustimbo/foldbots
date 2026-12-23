#!/usr/bin/env bash
# The web app's checks: the token generator, unit and component tests, how the driver ends the
# service and what it prints, a production build with type and lint checks, and what that build ships.
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== tools: node $(node --version), pnpm $(pnpm --version)"
pnpm install --frozen-lockfile
echo "== design tokens: generator tests"
node --test design/
echo "== web: the driver's own tests"
node --test apps/web/scripts/end.test.mjs apps/web/scripts/tell.test.mjs
echo "== web: unit and component tests"
pnpm --filter @foldbots/web test
echo "== web: production build (tokens up to date, tsc, eslint, vite)"
pnpm --filter @foldbots/web build
echo "== web: what the build ships"
node apps/web/scripts/check-bundle.mjs
