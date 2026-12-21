#!/usr/bin/env bash
# The web app's checks: the token generator, unit and component tests, a production build with
# type and lint checks, and what that build ships.
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== tools: node $(node --version), pnpm $(pnpm --version)"
pnpm install --frozen-lockfile
echo "== design tokens: generator tests"
node --test design/
echo "== web: unit and component tests"
pnpm --filter @foldbots/web test
echo "== web: production build (tokens up to date, tsc, eslint, vite)"
pnpm --filter @foldbots/web build
echo "== web: what the build ships"
node apps/web/scripts/check-bundle.mjs
