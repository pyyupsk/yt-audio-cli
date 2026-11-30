#!/usr/bin/env node
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");

const pkg = `@pyyupsk/yt-audio-cli-${process.platform}-${process.arch}`;
const exe = process.platform === "win32" ? "yt-audio-cli.exe" : "yt-audio-cli";

let bin;
try {
  bin = require.resolve(`${pkg}/bin/${exe}`);
} catch {
  console.error(`yt-audio-cli: no build for ${process.platform}-${process.arch} (${pkg} is not installed).`);
  process.exit(1);
}

// Some package managers drop the executable bit when they unpack.
if (process.platform !== "win32") {
  try {
    fs.accessSync(bin, fs.constants.X_OK);
  } catch {
    fs.chmodSync(bin, 0o755);
  }
}

// The binary gets Ctrl-C too and cleans up its files, so this process waits for it.
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => {});

const result = spawnSync(bin, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`yt-audio-cli: ${result.error.message}`);
  process.exit(1);
}
process.exit(result.status ?? 1);
