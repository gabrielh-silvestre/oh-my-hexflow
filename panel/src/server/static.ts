import fs from 'node:fs';
import type http from 'node:http';
import path from 'node:path';

const MIME_TYPES: Record<string, string> = {
  '.css': 'text/css; charset=utf-8',
  '.html': 'text/html; charset=utf-8',
  '.ico': 'image/x-icon',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.ttf': 'font/ttf',
  '.txt': 'text/plain; charset=utf-8',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
};

function contentTypeFor(filePath: string): string {
  const ext = path.extname(filePath).toLowerCase();
  return MIME_TYPES[ext] ?? 'application/octet-stream';
}

function isInsideRoot(root: string, target: string): boolean {
  return target === root || target.startsWith(root + path.sep);
}

function resolveRegularFile(root: string, candidate: string): string | null {
  try {
    const real = fs.realpathSync(candidate);
    if (!isInsideRoot(root, real)) {
      return null;
    }
    const stats = fs.statSync(real);
    return stats.isFile() ? real : null;
  } catch {
    return null;
  }
}

function sendFile(res: http.ServerResponse, filePath: string): void {
  const body = fs.readFileSync(filePath);
  res.writeHead(200, {
    'Content-Type': contentTypeFor(filePath),
    'Content-Length': String(body.byteLength),
    'Cache-Control': 'no-cache',
  });
  res.end(body);
}

export function createStaticHandler(
  staticDir: string,
): (pathname: string, res: http.ServerResponse) => void {
  const resolvedRoot = fs.realpathSync(staticDir);
  const indexFile = path.join(resolvedRoot, 'index.html');

  return (pathname: string, res: http.ServerResponse): void => {
    let decoded: string;
    try {
      decoded = decodeURIComponent(pathname);
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Bad Request');
      return;
    }

    if (decoded.includes('\0')) {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Bad Request');
      return;
    }

    const relative = decoded.replace(/^\/+/, '');
    if (relative === '') {
      sendFile(res, indexFile);
      return;
    }

    const candidate = path.resolve(resolvedRoot, relative);
    if (!isInsideRoot(resolvedRoot, candidate)) {
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not Found');
      return;
    }

    const existing = resolveRegularFile(resolvedRoot, candidate);
    if (existing !== null) {
      sendFile(res, existing);
      return;
    }

    // SPA routes (including segments with dots like /guidelines/a.b) fall back to index.html.
    sendFile(res, indexFile);
  };
}
