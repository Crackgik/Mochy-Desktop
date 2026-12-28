// listens to what the player of a music service sends its own server, and does nothing on any other page
(function () {
  if (!PLAYERS.includes(location.hostname) || window.__mochy) return;
  const wanted = ['authorization', 'media-user-token', 'client-token', 'app-platform', 'spotify-app-version'];
  const seen = new Set();

  function tell(name, value, url) {
    try {
      if (!name || !value) return;
      const key = name + '|' + value;
      if (seen.has(key)) return;
      if (seen.size > 400) seen.clear();
      seen.add(key);
      POST(JSON.stringify({ name: String(name).toLowerCase(), value: String(value), url: new URL(url || location.href, location.href).href }));
    } catch (e) {}
  }
  window.__mochy = { tell };

  function header(name, value, url) {
    if (wanted.includes(String(name).toLowerCase())) tell(name, value, url);
  }

  function headers(list, url) {
    try {
      if (!list) return;
      if (list instanceof Headers) list.forEach((value, name) => header(name, value, url));
      else if (Array.isArray(list)) list.forEach((pair) => header(pair[0], pair[1], url));
      else Object.keys(list).forEach((name) => header(name, list[name], url));
    } catch (e) {}
  }

  const isToken = (url) => /\/(api\/token|get_access_token|clienttoken)\b/.test(url);

  // spotify says in its answer whether a token belongs to an account
  function answer(url, text) {
    try {
      const found = JSON.parse(text);
      if (url.includes('/clienttoken')) {
        header('client-token', found.granted_token && found.granted_token.token, url);
      } else if (found.accessToken || found.clientId) {
        tell('mochy-spotify-token', JSON.stringify({ token: found.accessToken, anonymous: found.isAnonymous, clientId: found.clientId }), url);
      }
    } catch (e) {}
  }

  // a question to spotify's library, by its name and fingerprint
  function question(url, body) {
    try {
      if (!url.includes('/pathfinder/')) return;
      const address = new URL(url, location.href);
      const part = (name) => JSON.parse(address.searchParams.get(name) || '{}');
      const post = typeof body === 'string' && body[0] === '{';
      const asked = post ? JSON.parse(body) : { operationName: address.searchParams.get('operationName'), variables: part('variables'), extensions: part('extensions') };
      const saved = asked.extensions && asked.extensions.persistedQuery;
      if (!asked.operationName || !saved || !saved.sha256Hash) return;
      const key = 'question|' + asked.operationName + saved.sha256Hash;
      if (seen.has(key)) return;
      seen.add(key);
      address.search = '';
      tell('mochy-web-player-query', JSON.stringify({ name: asked.operationName, hash: saved.sha256Hash, variables: asked.variables || {}, url: address.href, post }), address.href);
    } catch (e) {}
  }

  const realFetch = window.fetch;
  window.fetch = function (input, init) {
    let url = '';
    try {
      url = String((input && input.url) || input || '');
      headers(input && input.headers, url);
      headers(init && init.headers, url);
      if (init && typeof init.body === 'string') question(url, init.body);
      else if (url.includes('/pathfinder/') && input && input.clone) input.clone().text().then((body) => question(url, body), () => {});
      else question(url, null);
    } catch (e) {}
    const result = realFetch.apply(this, arguments);
    if (isToken(url)) result.then((response) => response.clone().text()).then((text) => answer(url, text)).catch(() => {});
    return result;
  };

  const request = XMLHttpRequest.prototype;
  const { open, send, setRequestHeader } = request;
  request.open = function (method, url) {
    this.__mochyUrl = String(url);
    return open.apply(this, arguments);
  };
  request.setRequestHeader = function (name, value) {
    header(name, value, this.__mochyUrl);
    return setRequestHeader.apply(this, arguments);
  };
  request.send = function (body) {
    const url = this.__mochyUrl || '';
    question(url, body);
    if (isToken(url)) this.addEventListener('load', () => { try { answer(url, this.responseText); } catch (e) {} });
    return send.apply(this, arguments);
  };
})();
