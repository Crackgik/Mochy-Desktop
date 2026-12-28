// reads spotify's session and the fingerprints of its library questions out of its own page
(function () {
  const mochy = window.__mochy;
  if (!mochy || mochy.busy) return;
  const API = 'https://api-partner.spotify.com/pathfinder/v2/query';
  const json = (id, read) => { try { return JSON.parse(read(document.getElementById(id).textContent.trim())) || {}; } catch (e) { return {}; } };
  const session = json('session', (text) => text);
  const settings = json('appServerConfig', atob);
  if (session.accessToken || session.clientId || settings.clientVersion) {
    mochy.tell('mochy-spotify-token', JSON.stringify({ token: session.accessToken, anonymous: session.isAnonymous, clientId: session.clientId, clientVersion: settings.clientVersion }));
  }
  if (mochy.found) return;
  mochy.read = mochy.read || new Set();
  mochy.names = mochy.names || new Set();
  const loaded = [...document.scripts].map((script) => script.src).concat(performance.getEntriesByType('resource').map((entry) => entry.name));
  const fresh = [...new Set(loaded)].filter((url) => /spotifycdn\.com\/.*\.js(?:[?#]|$)/.test(url) && !mochy.read.has(url));
  if (!fresh.length) return;
  const names = 'libraryV\\d+|fetchLibraryTracks|fetchPlaylistContents|fetchPlaylistWithGatedEntityRelations|fetchPlaylist|profileAttributes';
  const shapes = [
    `["'](${names})["']\\s*,\\s*["']query["']\\s*,\\s*["']([0-9a-f]{64})["']`,
    `(?:operationName|name)\\s*:\\s*["'](${names})["'][^}]{0,220}?(?:sha256Hash|hash)\\s*:\\s*["']([0-9a-f]{64})["']`,
  ];
  mochy.busy = true;
  const look = (url) => {
    mochy.read.add(url);
    return fetch(url).then((response) => response.text()).then((code) => {
      for (const shape of shapes) {
        for (const [, name, hash] of code.matchAll(new RegExp(shape, 'g'))) {
          mochy.names.add(name);
          mochy.tell('mochy-web-player-query', JSON.stringify({ name, hash, url: API, post: true, guessed: true }), API);
        }
      }
    }).catch(() => {});
  };
  Promise.all(fresh.map(look)).then(() => {
    const has = (start) => [...mochy.names].some((name) => name.startsWith(start));
    mochy.found = has('libraryV') && has('fetchLibraryTracks') && has('fetchPlaylist');
    mochy.busy = false;
  });
})();
