import js from "@eslint/js";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import ts from "typescript-eslint";

export default ts.config(
  js.configs.recommended,
  ...ts.configs.recommended,
  ...svelte.configs.recommended,
  {
    languageOptions: { globals: { ...globals.browser } },
  },
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: {
      parserOptions: {
        projectService: true,
        extraFileExtensions: [".svelte"],
        parser: ts.parser,
      },
    },
  },
  {
    rules: {
      // Locale-free case changes break Turkish i/İ (ADR 0001, revision).
      "no-restricted-properties": [
        "error",
        { property: "toUpperCase", message: "Use toLocaleUpperCase(locale) (Turkish i/İ)." },
        { property: "toLowerCase", message: "Use toLocaleLowerCase(locale) (Turkish I/ı)." },
      ],
    },
  },
  { ignores: ["build/", ".svelte-kit/", "src-tauri/", "target/", "node_modules/"] },
);
