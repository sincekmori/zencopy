// Lint for what oxlint cannot parse: .astro components. Policy: every rule on
// as an error ("flat/all" + strict a11y); conflicts get resolved toward the
// elegant side, case by case. TypeScript in frontmatter and the lone .ts file
// are oxlint's job (run from the repo root) — eslint only looks at .astro.
import tsParser from "@typescript-eslint/parser";
import { includeIgnoreFile } from "eslint/config";
import { configs } from "eslint-plugin-astro";

const config = [
  // What git ignores here — what is built, generated or installed — is
  // nothing to lint.
  includeIgnoreFile(`${import.meta.dirname}/.gitignore`),
  ...configs["flat/all"],
  ...configs["flat/jsx-a11y-strict"],
  {
    files: ["**/*.astro"],
    languageOptions: {
      parserOptions: { parser: tsParser },
    },
  },
  {
    // The landing ships no JS bundle by design, and two of its scripts must
    // run before first paint (theme restore, locale redirect) — inline is the
    // correct form there, not an accident. The rule stays on everywhere else.
    files: ["src/components/Landing.astro"],
    rules: {
      "astro/no-unsafe-inline-scripts": "off",
    },
  },
  {
    // The architecture diagram is an SVG string computed by our own pure
    // function from label props it XML-escapes, and the logo in both headers
    // and the landing hero is an SVG string from the brand module
    // (src/lib/brand.ts) — no user or remote input ever reaches either, so
    // set:html is the intended form here, not an injection risk. The rule
    // stays on everywhere else.
    files: [
      "src/components/ArchitectureDiagram.astro",
      "src/components/Landing.astro",
      "src/components/SiteTitle.astro",
    ],
    rules: {
      "astro/no-set-html-directive": "off",
    },
  },
];

export default config;
