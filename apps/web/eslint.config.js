import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist", "dist-mock"] },
  {
    files: ["**/*.{ts,tsx}"],
    extends: [js.configs.recommended, ...tseslint.configs.strictTypeChecked],
    plugins: { "react-hooks": reactHooks },
    languageOptions: {
      globals: globals.browser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "@typescript-eslint/restrict-template-expressions": ["error", { allowNumber: true }],
      "@typescript-eslint/no-confusing-void-expression": ["error", { ignoreArrowShorthand: true }],
    },
  },
  {
    files: ["**/*.{js,mjs}"],
    extends: [js.configs.recommended],
    languageOptions: { globals: globals.node },
  },
  {
    // It runs in the page, as it is.
    files: ["public/**/*.js"],
    languageOptions: { sourceType: "script", globals: globals.browser },
  },
  {
    // Their page.evaluate callbacks run in the browser.
    files: ["scripts/approval-lock.mjs", "scripts/capture.mjs", "scripts/central.mjs", "scripts/channels.mjs", "scripts/designed.mjs", "scripts/first-bot.mjs", "scripts/first-paint.mjs", "scripts/formatted.mjs", "scripts/moving.mjs", "scripts/stray-taps.mjs", "scripts/updating.mjs", "scripts/wrong-taps.mjs", "scripts/confirms.mjs"],
    languageOptions: { globals: { ...globals.node, ...globals.browser } },
  },
);
