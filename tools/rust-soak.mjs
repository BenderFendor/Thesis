#!/usr/bin/env node
// Observe a running Rust deployment without changing its database. Run --help for options.
import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const options = { url: 'http://127.0.0.1:8000', seconds: 60, interval: 60, output: '', pid: 0 };
const args = process.argv.slice(2);
for (let index = 0; index < args.length; index += 1) {
  const name = args[index];
  if (name === '--help') {
    console.log('Usage: node tools/rust-soak.mjs --output PATH [--url URL] [--seconds 60] [--interval 60] [--pid PID]\nOptional bounded observer: records readiness, cache, job health and Linux process memory as JSONL. Extended observation is not a cutover gate.');
    process.exit(0);
  }
  const key = name.slice(2);
  if (!Object.hasOwn(options, key) || !args[index + 1]) {
    console.error(`Unknown or incomplete option: ${name}`);
    process.exit(2);
  }
  const value = args[++index];
  options[key] = ['seconds', 'interval', 'pid'].includes(key) ? Number(value) : value;
}
if (!options.output || !Number.isFinite(options.seconds) || options.seconds < 1
  || !Number.isFinite(options.interval) || options.interval < 1
  || !Number.isInteger(options.pid) || options.pid < 0) {
  console.error('Provide --output, positive finite seconds/interval, and a non-negative integer pid.');
  process.exit(2);
}
const output = resolve(options.output);
mkdirSync(dirname(output), { recursive: true });
const start = Date.now();
let samples = 0;
let failures = 0;
let minRss = Infinity;
let maxRss = 0;
async function get(path) {
  try {
    const response = await fetch(`${options.url.replace(/\/$/u, '')}${path}`, {
      signal: AbortSignal.timeout(15000),
    });
    const text = await response.text();
    let body;
    try { body = JSON.parse(text); } catch { body = text.slice(0, 300); }
    return { status: response.status, body };
  } catch (error) {
    return { status: 0, error: String(error) };
  }
}
function memory() {
  if (options.pid === 0) return null;
  try {
    const status = readFileSync(`/proc/${options.pid}/status`, 'utf8');
    const rss = Number(/^VmRSS:\s+(\d+)\s+kB$/mu.exec(status)?.[1]);
    const threads = Number(/^Threads:\s+(\d+)$/mu.exec(status)?.[1]);
    return { rss_kib: Number.isFinite(rss) ? rss : null, threads };
  } catch (error) {
    return { error: String(error) };
  }
}
function record(value) {
  appendFileSync(output, `${JSON.stringify(value)}\n`);
}
record({
  kind: 'start', at: new Date(start).toISOString(), url: options.url,
  requested_seconds: options.seconds, pid: options.pid || null
});
while (true) {
  const [health, cache, jobs] = await Promise.all([
    get('/health/ready'), get('/cache/status'), get('/debug/jobs'),
  ]);
  const processMemory = memory();
  const healthy = health.status === 200 && health.body?.ready === true;
  const failed = !healthy || cache.status !== 200 || (options.pid > 0 && processMemory?.error);
  if (failed) failures += 1;
  if (processMemory?.rss_kib !== null && Number.isFinite(processMemory?.rss_kib)) {
    minRss = Math.min(minRss, processMemory.rss_kib);
    maxRss = Math.max(maxRss, processMemory.rss_kib);
  }
  samples += 1;
  const elapsed = (Date.now() - start) / 1000;
  record({
    kind: 'sample', at: new Date().toISOString(), elapsed_seconds: elapsed,
    healthy: Boolean(!failed), health, cache, jobs, process: processMemory
  });
  console.log(`sample=${samples} elapsed=${Math.round(elapsed)}s ready=${healthy} failures=${failures}`);
  if (elapsed >= options.seconds) break;
  await delay(Math.min(options.interval, options.seconds - elapsed) * 1000);
}
const elapsed = (Date.now() - start) / 1000;
record({
  kind: 'finished', at: new Date().toISOString(), elapsed_seconds: elapsed,
  samples, failures, minimum_rss_kib: minRss === Infinity ? null : minRss, maximum_rss_kib: maxRss,
  review_required: 'Inspect job outcomes, memory trend, worker cycles and error logs; HTTP readiness alone does not establish cutover readiness.'
});
console.log(`Recorded ${samples} samples to ${output}.`);
process.exit(failures === 0 ? 0 : 1);
