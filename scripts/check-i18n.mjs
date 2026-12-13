#!/usr/bin/env node
/**
 * i18n usage lint (see docs/I18N.md, "Tooling").
 *
 * build.rs already gates the catalog schema hard (key pattern, en
 * completeness, placeholder parity, plural `other`). This script adds the
 * usage-level checks that a build cannot see:
 *
 *   1. every key referenced from the web UI resolves in en.json;
 *   2. dynamic key prefixes (`` `status.${status}` ``) match existing keys;
 *   3. keys unused by either surface are listed for deletion;
 *   4. plural objects cover every category a locale's rule can emit.
 *
 * Errors exit non-zero; unused-key reports are warnings.
 */
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const I18N_DIR = path.join(ROOT, "assets", "i18n");
const BASE = "en";

const errors = [];
const warnings = [];

// --- load catalogs ----------------------------------------------------------
const catalogs = {};
for (const file of fs.readdirSync(I18N_DIR).sort()) {
  if (!file.endsWith(".json")) continue;
  const lang = path.basename(file, ".json");
  catalogs[lang] = JSON.parse(fs.readFileSync(path.join(I18N_DIR, file), "utf8"));
}
const languages = Object.keys(catalogs);
if (!catalogs[BASE]) {
  console.error(`fatal: ${BASE}.json missing`);
  process.exit(1);
}

// Must mirror the plural rules in build.rs.
const PLURAL_RULES = {
  en: ["one", "other"],
  de: ["one", "other"],
  es: ["one", "many", "other"],
  fr: ["one", "many", "other"],
  it: ["one", "many", "other"],
  zh: ["other"],
};

// --- schema (mirror of build.rs, friendlier output) --------------------------
const KEY_RE = /^(?:native|web|shared)\.[a-z][a-zA-Z0-9]*(?:\.[a-zA-Z0-9]+)+$/;

for (const [lang, table] of Object.entries(catalogs)) {
  for (const [key, value] of Object.entries(table)) {
    if (!KEY_RE.test(key)) errors.push(`${lang}: invalid key \`${key}\``);
    if (value && typeof value === "object") {
      if (!value.other) errors.push(`${lang}: plural \`${key}\` has no \`other\``);
      for (const category of Object.keys(value)) {
        if (!["one", "two", "few", "many", "other"].includes(category)) {
          errors.push(`${lang}: \`${key}\` has unknown plural category \`${category}\``);
        }
      }
    }
  }
}
for (const key of Object.keys(catalogs[BASE])) {
  for (const lang of languages) {
    if (lang === BASE) continue;
    const enValue = catalogs[BASE][key];
    const value = catalogs[lang][key];
    if (value === undefined) continue; // partial translation
    const enKind = typeof enValue === "object" ? "plural" : "string";
    const kind = typeof value === "object" ? "plural" : "string";
    if (enKind !== kind) errors.push(`${lang}: \`${key}\` is ${kind}, ${BASE} is ${enKind}`);
  }
}

// --- usage -------------------------------------------------------------------
const appJs = fs.readFileSync(path.join(ROOT, "src/web/app.js"), "utf8");
const indexHtml = fs.readFileSync(path.join(ROOT, "src/web/index.html"), "utf8");

// Literal keys: t("…") / tPlural("…") calls, data-i18n* attributes, and any
// other bare "web.*"-style literals (ternaries assigned to variables before a
// t() call). Literals ending in "." are concatenation prefixes feeding dynamic
// keys (e.g. `"web.error." + errorCodeKey(code)`) — classified later.
const referenced = new Set();
for (const m of appJs.matchAll(/\bt(?:Plural)?\("([^"]+)"/g)) referenced.add(m[1]);
for (const m of indexHtml.matchAll(/data-i18n(?:-[a-z]+)?="([^"]+)"/g)) referenced.add(m[1]);
const bareWebLiterals = [...appJs.matchAll(/"(web\.[a-zA-Z0-9.]+)"/g)].map((m) => m[1]);

// Dynamic prefixes: `web.status.${status}` and friends. Only templates whose
// prefix is a catalog namespace count — other interpolations (e.g. `v${…}`
// version labels) are not keys.
const dynamicPrefixes = [];
for (const m of appJs.matchAll(/["`]((?:web|native|shared)\.[a-zA-Z0-9.]+)\$\{/g)) {
  const prefix = m[1].replace(/\.+$/, "");
  if (!dynamicPrefixes.includes(prefix)) dynamicPrefixes.push(prefix);
}
for (const literal of bareWebLiterals) {
  if (literal.endsWith(".")) {
    const prefix = literal.replace(/\.+$/, "");
    if (!dynamicPrefixes.includes(prefix)) dynamicPrefixes.push(prefix);
  } else {
    referenced.add(literal);
  }
}

// Native-side keys referenced via Tr:: variants (every src module except the
// runtime itself, so tray/android call sites count too).
const nativeRs = fs.readdirSync(path.join(ROOT, "src"))
  .filter((file) => file.endsWith(".rs") && file !== "i18n.rs")
  .map((file) => fs.readFileSync(path.join(ROOT, "src", file), "utf8"))
  .join("\n");
const nativeVariants = new Set();
for (const m of nativeRs.matchAll(/\bTr::([A-Z][A-Za-z0-9]*)/g)) {
  nativeVariants.add(m[1]);
}

// Reverse map: build the variant name per en key exactly as build.rs does.
const keyToVariant = {};
for (const key of Object.keys(catalogs[BASE])) {
  const variant = key
    .split(".")
    .map((s) => (s ? s[0].toUpperCase() + s.slice(1) : s))
    .join("");
  keyToVariant[key] = variant;
}
const referencedNativeKeys = new Set();
for (const variant of nativeVariants) {
  const key = Object.keys(keyToVariant).find((k) => keyToVariant[k] === variant);
  if (key) referencedNativeKeys.add(key);
  else errors.push(`src: Tr::${variant} has no catalog key`);
}

// --- 1) every referenced key resolves ----------------------------------------
const baseKeys = new Set(Object.keys(catalogs[BASE]));
for (const key of referenced) {
  if (!baseKeys.has(key)) errors.push(`web UI references missing key \`${key}\``);
}
for (const key of referencedNativeKeys) {
  if (!baseKeys.has(key)) errors.push(`native UI references missing key \`${key}\``);
}

// --- 2) dynamic prefixes match at least one key -------------------------------
for (const prefix of dynamicPrefixes) {
  const matches = [...baseKeys].filter((k) => k.startsWith(prefix + "."));
  if (matches.length === 0) {
    errors.push(`dynamic key prefix \`${prefix}.\${…}\` matches no catalog key`);
  }
}

// --- 3) unused keys ------------------------------------------------------------
const used = new Set([...referenced, ...referencedNativeKeys]);
const prefixMatched = new Set();
for (const prefix of dynamicPrefixes) {
  for (const key of baseKeys) {
    if (key.startsWith(prefix + ".")) prefixMatched.add(key);
  }
}
const unused = [...baseKeys].filter((k) => !used.has(k) && !prefixMatched.has(k));
if (unused.length) {
  warnings.push(`keys unused by either surface (candidates for deletion):`);
  for (const key of unused) warnings.push(`  - ${key}`);
}

// --- 4) plural category coverage per locale -----------------------------------
for (const [key, value] of Object.entries(catalogs[BASE])) {
  if (!value || typeof value !== "object") continue;
  for (const lang of languages) {
    if (lang === BASE) continue;
    const table = catalogs[lang][key];
    if (!table || typeof table !== "object") continue;
    for (const category of PLURAL_RULES[lang] ?? ["other"]) {
      if (!(category in table)) {
        warnings.push(
          `${lang}: plural \`${key}\` lacks category \`${category}\` (runtime falls back to \`other\`)`,
        );
      }
    }
  }
}

// --- report --------------------------------------------------------------------
for (const message of warnings) console.log(`warning: ${message}`);
for (const message of errors) console.error(`error: ${message}`);
console.log(
  `i18n lint: ${languages.length} languages, ${baseKeys.size} keys, ` +
    `${referenced.size} web references, ${nativeVariants.size} native references`,
);
if (errors.length) process.exit(1);
