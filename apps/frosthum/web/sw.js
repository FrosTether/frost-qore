// Offline shell. API calls always go to the network.
const CACHE = 'frosthum-v4';
const SHELL = ['./', 'index.html', 'style.css', 'app.js', 'sine4.js', 'tones.js', 'miner.js', 'vendor/words.js', 'drive.js', 'device.js', 'trip.js', 'config.js', 'vendor/pq.js', 'manifest.webmanifest', 'icon.svg'];
self.addEventListener('install', (e) => e.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL))));
self.addEventListener('activate', (e) => e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== CACHE).map((k) => caches.delete(k))))));
self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (url.origin !== location.origin || url.pathname.includes('/api/') || e.request.method !== 'GET') return;
  e.respondWith(fetch(e.request).then((r) => { const copy = r.clone(); caches.open(CACHE).then((c) => c.put(e.request, copy)); return r; })
    .catch(() => caches.match(e.request)));
});
