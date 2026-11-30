#!/usr/bin/env node
const { spawnSync } = require("node:child_process");

const pkg = `@pyyupsk/yt-audio-cli-${process.platform}-${process.arch}`;
const exe = process.platform === "win32" ? "yt-audio-cli.exe" : "yt-audio-cli";

let bin;
try {
  bin = require.resolve(`${pkg}/bin/${exe}`);
} catch {
  console.error(`yt-audio-cli: no build for ${process.platform}-${process.arch} (${pkg} is not installed).`);
  process.exit(1);
}

// The binary gets Ctrl-C too and cleans up its files, so this process waits for it.
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => {});

const result = spawnSync(bin, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`yt-audio-cli: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status ?? 1);
