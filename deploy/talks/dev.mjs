// Loopback-only same-origin preview for the generated .com site. No live accounts.
import { readFile, realpath } from 'node:fs/promises';
import { extname, join, relative, isAbsolute } from 'node:path';
import { talksServer, devOrigin } from './api.mjs';

const root = await realpath(process.argv[2] || 'website/dist/com');
const types = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json',
  '.webmanifest': 'application/manifest+json', '.woff2': 'font/woff2', '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon', '.png': 'image/png', '.webp': 'image/webp', '.jpg': 'image/jpeg',
};
async function preview(req, res) {
  try {
    const { pathname } = new URL(req.url, devOrigin);
    if (!/^\/[a-z0-9_./-]*$/i.test(pathname) || req.method !== 'GET') throw new Error();
    const file = await realpath(join(root, pathname, pathname.endsWith('/') ? 'index.html' : ''));
    const local = relative(root, file);
    const type = types[extname(file)];
    if (isAbsolute(local) || local.startsWith('..') || !type) throw new Error();
    const data = await readFile(file);
    res.writeHead(200, { 'Content-Type': type, 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer' });
    res.end(data);
  } catch {
    res.writeHead(404).end();
  }
}
talksServer({ preview }).listen(40921, '127.0.0.1', () => console.log(`Local preview: ${devOrigin}/talks/`));
