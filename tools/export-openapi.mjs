#!/usr/bin/env node
// Export or check the Rust-owned OpenAPI contract. Run with --help for options.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
let output = join(root, 'backend/openapi.json');
let check = false;
let binary;
for (let index = 0; index < args.length; index += 1) {
  const arg = args[index];
  if (arg === '--help') {
    console.log('Usage: node tools/export-openapi.mjs [--check] [--output PATH] [--binary PATH]\nExports thesis-server --openapi without starting services or loading project environment files.');
    process.exit(0);
  }
  if (arg === '--check') check = true;
  else if ((arg === '--output' || arg === '--binary') && args[index + 1]) {
    const value = resolve(args[++index]);
    if (arg === '--output') output = value;
    else binary = value;
  } else {
    console.error(`Unknown or incomplete option: ${arg}`);
    process.exit(2);
  }
}

// Schema-only startup exits before dotenv or provider initialization. Keep Cargo's project context.
const cwd = root;
const command = binary ?? 'cargo';
const commandArgs = binary ? ['--openapi'] : [
  'run', '--offline', '--locked', '--manifest-path', join(root, 'backend/Cargo.toml'),
  '-p', 'thesis-server', '--', '--openapi',
];
const result = spawnSync(command, commandArgs, { cwd, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
if (result.error || result.status !== 0) {
  console.error(result.error?.message ?? result.stderr);
  process.exit(1);
}
const spec = JSON.parse(result.stdout);
const missing = new Set();
function resolveReference(reference) {
  let target = spec;
  for (const part of reference.slice(2).split('/')) {
    target = target?.[part.replaceAll('~1', '/').replaceAll('~0', '~')];
  }
  return target;
}
function validateReferences(value) {
  if (value === null || typeof value !== 'object') return;
  const reference = value.$ref;
  if (typeof reference === 'string' && reference.startsWith('#/') && resolveReference(reference) === undefined) {
    missing.add(reference);
  }
  for (const child of Object.values(value)) validateReferences(child);
}
validateReferences(spec);
if (missing.size > 0) {
  console.error(`Unresolved OpenAPI references:\n${[...missing].sort().join('\n')}`);
  process.exit(1);
}
const rendered = `${JSON.stringify(spec, null, 2)}\n`;
if (check) {
  if (!existsSync(output) || readFileSync(output, 'utf8') !== rendered) {
    console.error(`Rust OpenAPI contract drift: regenerate ${output}`);
    process.exit(1);
  }
  console.log(`Rust OpenAPI contract is current: ${output}`);
} else {
  writeFileSync(output, rendered);
  console.log(`Wrote Rust OpenAPI contract: ${output}`);
}
