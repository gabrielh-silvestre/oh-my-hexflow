import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const panelRoot = path.resolve(import.meta.dirname, '..');
const expectedNode = fs.readFileSync(path.join(panelRoot, '.node-version'), 'utf8').trim();

if (process.versions.node !== expectedNode) {
  console.error(`expected Node ${expectedNode}, got ${process.versions.node}`);
  process.exit(1);
}

function collectAssets(rootDir, currentDir, out) {
  const entries = fs.readdirSync(currentDir, { withFileTypes: true });
  entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  for (const entry of entries) {
    const fullPath = path.join(currentDir, entry.name);
    if (entry.isDirectory()) {
      collectAssets(rootDir, fullPath, out);
    } else if (entry.isFile()) {
      const key = path.relative(rootDir, fullPath).split(path.sep).join('/');
      out[key] = fullPath;
    }
  }
}

execFileSync('npm', ['run', 'build'], { cwd: panelRoot, stdio: 'inherit' });

const browserDist = path.join(panelRoot, 'dist', 'browser', 'browser');
const assets = {};
collectAssets(browserDist, browserDist, assets);

const stagingDir = fs.mkdtempSync(path.join(os.tmpdir(), 'omhl-panel-sea-'));
const bundlePath = path.join(stagingDir, 'server.cjs');
const blobPath = path.join(stagingDir, 'sea.blob');
const seaConfigPath = path.join(stagingDir, 'sea.json');

try {
  await build({
    entryPoints: [path.join(panelRoot, 'src', 'server', 'main.ts')],
    bundle: true,
    platform: 'node',
    format: 'cjs',
    target: 'node24',
    outfile: bundlePath,
    define: {
      'import.meta.url': '__importMetaUrl',
      'import.meta.dirname': '__importMetaDirname',
      'import.meta.filename': '__importMetaFilename',
    },
    banner: {
      js: 'const __importMetaUrl=require("node:url").pathToFileURL(process.execPath).href,__importMetaDirname=require("node:path").dirname(process.execPath),__importMetaFilename=process.execPath;',
    },
  });

  fs.writeFileSync(
    seaConfigPath,
    JSON.stringify({
      main: bundlePath,
      output: blobPath,
      disableExperimentalSEAWarning: true,
      assets,
    }),
  );

  execFileSync(process.execPath, ['--experimental-sea-config', seaConfigPath], {
    stdio: 'inherit',
  });

  const outExe = path.join(panelRoot, 'dist', 'omhl-panel');
  fs.mkdirSync(path.dirname(outExe), { recursive: true });
  fs.copyFileSync(process.execPath, outExe);

  const postjectCli = path.join(panelRoot, 'node_modules', 'postject', 'dist', 'cli.js');
  execFileSync(
    process.execPath,
    [
      postjectCli,
      outExe,
      'NODE_SEA_BLOB',
      blobPath,
      '--sentinel-fuse',
      'NODE_SEA_FUSE_fce680ab2cc467b6e072b8b5df1996b2',
    ],
    { stdio: 'inherit' },
  );

  fs.chmodSync(outExe, 0o755);
} finally {
  for (const file of [bundlePath, blobPath, seaConfigPath]) {
    if (fs.existsSync(file)) {
      fs.unlinkSync(file);
    }
  }
  fs.rmdirSync(stagingDir);
}
