#!/usr/bin/env node
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const sourcePath = join(
  root,
  "docs/protocols/nexg2/factory-presets-source-2026-12-03.json",
);
const metaPath = join(root, "docs/protocols/nexg2/factory-presets-meta.json");
const catalogPath = join(root, "docs/protocols/nexg2/factory-presets.json");

const sourceBytes = readFileSync(sourcePath);
const source = JSON.parse(sourceBytes.toString("utf8"));
const meta = JSON.parse(readFileSync(metaPath, "utf8"));

const sourceSha256 = createHash("sha256").update(sourceBytes).digest("hex");
if (sourceSha256 !== meta.source_sha256) {
  console.error(
    `factory source sha256 ${sourceSha256} does not match meta ${meta.source_sha256}`,
  );
  process.exit(1);
}

const presets = [...source.presets]
  .sort((a, b) => a.bank - b.bank || a.preset - b.preset)
  .map(({ bank, preset, name, tone }) => ({ bank, preset, name, tone }));

const catalog = {
  format_version: 1,
  captured_at: meta.captured_at,
  device: meta.device,
  presets,
};
const text = `${JSON.stringify(catalog, null, 2)}\n`;

if (process.argv.includes("--check")) {
  const current = readFileSync(catalogPath, "utf8");
  if (current !== text) {
    console.error(
      `${catalogPath} is out of date; run node scripts/build-factory-presets.mjs`,
    );
    process.exit(1);
  }
  process.exit(0);
}

writeFileSync(catalogPath, text);
