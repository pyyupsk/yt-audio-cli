// Builds the npm packages from the CI binaries.
// Usage: node npm/pack.mjs <version> <folder with yt-audio-cli-<target> files> <out folder>
import { chmodSync, copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const [version, binaries, out] = process.argv.slice(2);
if (!version || !binaries || !out) {
  console.error("usage: node npm/pack.mjs <version> <binaries> <out>");
  process.exit(2);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const name = "@pyyupsk/yt-audio-cli";
const targets = {
  "linux-x64": "x86_64-unknown-linux-musl",
  "linux-arm64": "aarch64-unknown-linux-musl",
  "darwin-x64": "x86_64-apple-darwin",
  "darwin-arm64": "aarch64-apple-darwin",
  "win32-x64": "x86_64-pc-windows-msvc",
};
const common = {
  version,
  license: "MIT",
  repository: { type: "git", url: "git+https://github.com/pyyupsk/yt-audio-cli.git" },
};

function write(dir, pkg, files) {
  mkdirSync(join(dir, "bin"), { recursive: true });
  for (const [from, to] of files) copyFileSync(from, join(dir, to));
  copyFileSync(join(root, "LICENSE"), join(dir, "LICENSE"));
  writeFileSync(join(dir, "package.json"), `${JSON.stringify(pkg, null, 2)}\n`);
}

for (const [platform, target] of Object.entries(targets)) {
  const [os, cpu] = platform.split("-");
  const exe = os === "win32" ? "yt-audio-cli.exe" : "yt-audio-cli";
  const dir = join(out, platform);
  write(
    dir,
    { name: `${name}-${platform}`, description: `yt-audio-cli binary for ${platform}`, ...common, os: [os], cpu: [cpu] },
    [[join(binaries, `yt-audio-cli-${target}${os === "win32" ? ".exe" : ""}`), `bin/${exe}`]],
  );
  chmodSync(join(dir, "bin", exe), 0o755);
}

write(
  join(out, "main"),
  {
    name,
    description: "Save audio from YouTube as Opus, AAC, MP3 or WAV, with no yt-dlp or FFmpeg",
    ...common,
    bin: { "yt-audio-cli": "bin/yt-audio-cli.js" },
    engines: { node: ">=18" },
    optionalDependencies: Object.fromEntries(Object.keys(targets).map((p) => [`${name}-${p}`, version])),
  },
  [
    [join(root, "npm/bin/yt-audio-cli.js"), "bin/yt-audio-cli.js"],
    [join(root, "README.md"), "README.md"],
  ],
);
