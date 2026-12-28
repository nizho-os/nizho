// The page the phone runs for "Send to phone". The format ("nz1") is described in ../src/nz.rs.
// Built into page.js by build.sh, with these pinned libraries (MIT): @noble/ciphers, @noble/hashes,
// @noble/curves. Nothing here uses eval, storage, or anything from outside this computer.
import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { x25519 } from '@noble/curves/ed25519.js';

window.nzStarted = true;
const CHUNK = 65536, TAG = 16, ALPHABET = '23456789abcdefghjkmnpqrstuvwxyz';
const ICON = { download: 'M224,144v64a8,8,0,0,1-8,8H40a8,8,0,0,1-8-8V144a8,8,0,0,1,16,0v56H208V144a8,8,0,0,1,16,0Zm-101.66,5.66a8,8,0,0,0,11.32,0l40-40a8,8,0,0,0-11.32-11.32L136,124.69V32a8,8,0,0,0-16,0v92.69L93.66,98.34a8,8,0,0,0-11.32,11.32Z', 'application/pdf': 'M222,152a6,6,0,0,1-6,6H190v20h18a6,6,0,0,1,0,12H190v18a6,6,0,0,1-12,0V152a6,6,0,0,1,6-6h32A6,6,0,0,1,222,152ZM90,172a26,26,0,0,1-26,26H54v10a6,6,0,0,1-12,0V152a6,6,0,0,1,6-6H64A26,26,0,0,1,90,172Zm-12,0a14,14,0,0,0-14-14H54v28H64A14,14,0,0,0,78,172Zm84,8a34,34,0,0,1-34,34H112a6,6,0,0,1-6-6V152a6,6,0,0,1,6-6h16A34,34,0,0,1,162,180Zm-12,0a22,22,0,0,0-22-22H118v44h10A22,22,0,0,0,150,180ZM42,112V40A14,14,0,0,1,56,26h96a6,6,0,0,1,4.25,1.76l56,56A6,6,0,0,1,214,88v24a6,6,0,0,1-12,0V94H152a6,6,0,0,1-6-6V38H56a2,2,0,0,0-2,2v72a6,6,0,0,1-12,0ZM158,82h35.52L158,46.48Z', 'application/zip': 'M184,146H168a6,6,0,0,0-6,6v56a6,6,0,0,0,12,0V198h10a26,26,0,0,0,0-52Zm0,40H174V158h10a14,14,0,0,1,0,28Zm-50-34v56a6,6,0,0,1-12,0V152a6,6,0,0,1,12,0ZM94,208a6,6,0,0,1-6,6H56a6,6,0,0,1-5.21-9l26.87-47H56a6,6,0,0,1,0-12H88a6,6,0,0,1,5.21,9L66.34,202H88A6,6,0,0,1,94,208ZM212.24,83.76l-56-56A6,6,0,0,0,152,26H56A14,14,0,0,0,42,40v72a6,6,0,0,0,12,0V40a2,2,0,0,1,2-2h90V88a6,6,0,0,0,6,6h50v18a6,6,0,0,0,12,0V88A6,6,0,0,0,212.24,83.76ZM158,82V46.48L193.52,82Z' };
const enc = new TextEncoder(), dec = new TextDecoder();
const m = document.getElementById('m');
const none = new Uint8Array(0), zero = new Uint8Array(12);

const derive = (ikm, salt, info, n = 32) => hkdf(sha256, ikm, salt, enc.encode(info), n);
const seal = (key, plain) => chacha20poly1305(key, zero).encrypt(plain);
const open = (key, sealed) => chacha20poly1305(key, zero).decrypt(sealed);
const hex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
const random = (n) => crypto.getRandomValues(new Uint8Array(n)); // works on plain-HTTP pages
const join = (...parts) => { const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0)); let at = 0; for (const p of parts) { out.set(p, at); at += p.length; } return out; };
function b64url(bytes) {
  let s = ''; for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}
const body = async (r) => new Uint8Array(await r.arrayBuffer());

// ---- what is on screen

function el(tag, cls, text) { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; }
function svg(path, px) {
  const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg'), p = document.createElementNS(ns, 'path');
  s.setAttribute('viewBox', '0 0 256 256'); s.setAttribute('width', px); s.setAttribute('height', px); s.setAttribute('fill', 'currentColor'); s.setAttribute('aria-hidden', 'true');
  p.setAttribute('d', path); s.append(p); return s;
}
function message(title, text, note) {
  document.title = 'Send to phone';
  const parts = [el('h1', 'first', title), el('p', '', text)];
  if (note) parts.push(el('p', 'note', note));
  m.replaceChildren(...parts);
}
const GONE = {
  wrong_number: ['This code has stopped', 'A different number was chosen on the computer, so nothing was sent.', 'Ask for a new code, scan it, and choose the number that appears here.'],
  opened_again: ['This code was already opened', 'The computer gives the file to the page that was open when the number was chosen. Opening the code again does not get it.', 'Ask for a new code and scan it.'],
  not_chosen: ['Another phone was chosen', 'This phone did not get the file. The computer sends it to one phone only.', 'If this was a mistake, ask the sender for a new code and scan it.'],
  time_ran_out: ['Time ran out', 'This code has stopped, and nothing was sent.', 'Still want the file? Ask for a new code and scan it.'],
  busy: ['This code is busy', 'This code was opened too many times. Ask for a new one.', 'Nothing was sent to this phone.'],
  damaged: ["The file didn't arrive whole", "The file was changed or damaged on the way, so this page didn't keep it.", 'Ask for a new code and scan it.'],
  stopped: ['This code has stopped', 'Ask for a new code and scan it.', ''],
};
function gone(why) { const t = GONE[why] || GONE.stopped; message(t[0], t[1], t[2]); }
function size(bytes) {
  if (bytes < 1024) return bytes + ' byte' + (bytes === 1 ? '' : 's');
  let value = bytes / 1024, unit = 'KiB';
  for (const next of ['MiB', 'GiB', 'TiB']) { if (value < 1024) break; value /= 1024; unit = next; }
  return value.toFixed(1) + ' ' + unit;
}

// ---- the session

let K, S, sid, have = '', kept = false, stop = false, getting = 0;

async function hello(text) {
  K = enc.encode(text);
  const secret = random(32), mine = x25519.getPublicKey(secret), salt = random(16);
  const id = hex(derive(K, none, 'nz1 id', 8));
  const r = await fetch('/h/' + id + '/' + b64url(join(salt, seal(derive(K, salt, 'nz1 hello'), mine))), { cache: 'no-store' });
  if (r.status === 404) return 'key';
  if (!r.ok) return 'stopped';
  const plain = open(derive(K, salt, 'nz1 hello answer'), await body(r));
  if (plain[0] !== 1) return dec.decode(plain.subarray(1));
  const theirs = plain.subarray(1, 33), shared = x25519.getSharedSecret(secret, theirs);
  if (shared.every((b) => b === 0)) return 'stopped';
  S = derive(join(shared, K), join(mine, theirs), 'nz1 session');
  sid = hex(derive(S, none, 'nz1 sid', 16));
  return '';
}

// One sealed question. The answer opens only with the key made from this question's salt and kind.
async function ask(kind, what) {
  const salt = random(16);
  const sealed = join(salt, seal(derive(S, salt, 'nz1 ask'), enc.encode(JSON.stringify({ ask: kind, ...what }))));
  const r = await fetch('/t/' + sid + '/' + b64url(sealed), { cache: 'no-store' });
  return { r, salt, answer: async () => JSON.parse(dec.decode(open(derive(S, salt, 'nz1 answer|' + kind), await body(r)))) };
}

// A file or preview: 16 bytes of salt, then chunks that are each checked. Anything wrong throws.
// `damaged` is set when a chunk failed its check, as opposed to the connection ending.
async function stream(kind, n, length, progress) {
  const q = await ask(kind, { file: n });
  if (q.r.status !== 200) { const e = new Error('answer'); e.answer = await q.answer(); throw e; }
  const reader = q.r.body.getReader(), chunks = Math.max(1, Math.ceil(length / CHUNK));
  const want = (i) => (i === chunks - 1 ? length - CHUNK * (chunks - 1) : CHUNK) + TAG;
  let fsalt = new Uint8Array(16), head = 0, cipher = null, buf = new Uint8Array(CHUNK + TAG), fill = 0, i = 0, got = 0;
  let blobs = [], parts = [], held = 0;
  const fail = (text, damaged) => { const e = new Error(text); e.damaged = damaged; e.attempt = head === 16 ? hex(fsalt) : ''; return e; };
  try {
    for (;;) {
      let step;
      try { step = await reader.read(); } catch (_) { throw fail('ended', false); }
      if (step.done) break;
      const value = step.value; let at = 0;
      if (head < 16) { const take = Math.min(16 - head, value.length); fsalt.set(value.subarray(0, take), head); head += take; at = take; }
      while (at < value.length) {
        if (i >= chunks) throw fail('more data than the file has', true);
        const take = Math.min(want(i) - fill, value.length - at);
        buf.set(value.subarray(at, at + take), fill); fill += take; at += take;
        if (fill === want(i)) {
          if (!cipher) cipher = derive(S, join(q.salt, fsalt), 'nz1 ' + kind + '|' + n + '|' + length);
          const nonce = new Uint8Array(12); let v = i;
          for (let p = 10; p >= 0 && v > 0; p--) { nonce[p] = v % 256; v = Math.floor(v / 256); }
          nonce[11] = i === chunks - 1 ? 1 : 0;
          let plain;
          try { plain = chacha20poly1305(cipher, nonce).decrypt(buf.subarray(0, fill)); } catch (_) { throw fail('changed', true); }
          parts.push(plain); held += plain.length; got += plain.length; i++; fill = 0;
          if (held >= 8 * 1048576) { blobs.push(new Blob(parts)); parts = []; held = 0; }
        }
      }
      if (progress) progress(got);
    }
    // A clean end in the wrong place is a cut, whoever made it.
    if (fill !== 0 || i !== chunks || got !== length) throw fail('cut short', head === 16 && i > 0 && fill === 0);
  } catch (e) { blobs = []; parts = []; try { reader.cancel(); } catch (_) {} throw e; }
  if (parts.length) blobs.push(new Blob(parts));
  return { blobs, attempt: hex(fsalt) };
}

// Types a browser might open as a page of this address instead of saving.
const saveType = (mime) => (/html|xml|svg|script/i.test(mime) ? 'application/octet-stream' : mime || 'application/octet-stream');

async function download(n, f, button, line) {
  button.disabled = true; line.textContent = 'Getting the file'; getting++;
  try {
    const got = await stream('file', n, f.size, (bytes) => { line.textContent = 'Getting the file, ' + Math.floor(f.size ? bytes / f.size * 100 : 100) + ' %'; });
    // The file is whole and checked: keep it and offer it first, then tell the computer. If that
    // word is lost, the computer says "not finished" about a file the phone has, never the reverse.
    kept = true;
    const a = el('a', button.className, button.classList.contains('hit') ? '' : 'Save the file');
    if (button.classList.contains('hit')) { a.append(svg(ICON.download, 20)); a.setAttribute('aria-label', 'Save ' + f.name); }
    a.href = URL.createObjectURL(new Blob(got.blobs, { type: saveType(f.mime) })); a.download = f.name;
    let pressed = false; a.addEventListener('click', () => { pressed = true; });
    button.replaceWith(a);
    line.textContent = "The whole file arrived. If it wasn't saved, tap Save the file.";
    // Tell the computer before the browser is asked to save: Safari on an iPhone puts a question over the
    // page there, and the page may stand still behind it. No answer must not hold back the saving.
    const told = (async () => {
      for (let tries = 0; tries < 4; tries++) {
        try { await (await ask('result', { file: n, attempt: got.attempt, result: 'arrived' })).answer(); return; } catch (_) { await new Promise((r) => setTimeout(r, 1500)); }
      }
    })();
    await Promise.race([told, new Promise((r) => setTimeout(r, 2000))]);
    if (!pressed) a.click();
    await told;
  } catch (e) {
    if (e.answer) { if (e.answer.state === 'gone') return gone(e.answer.why); return gone(e.answer.error === 'too_big' ? 'stopped' : 'stopped'); }
    if (e.damaged) {
      try { await ask('result', { file: n, attempt: e.attempt, result: 'refused' }); } catch (_) {}
      stop = true; return gone('damaged');
    }
    try { if (e.attempt) await ask('result', { file: n, attempt: e.attempt, result: 'broken' }); } catch (_) {}
    line.textContent = 'The connection ended before the whole file arrived. Nothing was kept.';
    button.disabled = false;
  } finally { getting--; }
}

async function preview(n, f, into) {
  try {
    const got = await stream('preview', n, f.preview_size, null);
    const img = el('img'); img.alt = ''; img.src = URL.createObjectURL(new Blob(got.blobs, { type: /^image\/(jpeg|png)$/.test(f.preview) ? f.preview : 'image/jpeg' }));
    into.replaceChildren(img);
  } catch (_) {}
}

function files(state) {
  document.title = 'Send to phone';
  const list = state.files, minutes = Math.ceil(state.seconds / 60);
  const count = list.length === 1 ? 'one download' : list.length + ' downloads';
  const note = el('p', 'note', 'Sent from a computer on your network, encrypted on the way. Someone on this network who alters the connection could still read or change it. This page checks that the whole file arrived unchanged. '
    + "It doesn't scan it for harmful content. This page stops after " + count + ' or ' + minutes + ' minute' + (minutes === 1 ? '' : 's') + '.');
  const big = 'This way works for files up to ' + size(state.limit) + '. Use a cable or the LocalSend app.';
  if (list.length === 1) {
    const f = list[0], parts = [];
    const icon = ICON[f.mime];
    let pic = null;
    if (f.preview || icon) { pic = el('div', 'pic'); if (icon) pic.append(svg(icon, 112)); parts.push(pic); }
    parts.push(el('h1', pic ? '' : 'first', f.name), el('p', '', f.kind + ', ' + size(f.size)));
    const line = el('p', 'note', f.too_big ? big : '');
    if (f.too_big) parts.push(el('h1', '', "Too big for the phone's browser"));
    else if (!f.done) {
      const b = el('button', 'btn'); b.append(svg(ICON.download, 20), 'Download'); b.type = 'button';
      b.addEventListener('click', () => download(0, f, b, line)); parts.push(b);
    }
    parts.push(line, note); m.replaceChildren(...parts);
    if (f.preview && pic) preview(0, f, pic);
    return;
  }
  const total = list.reduce((n, f) => n + f.size, 0), ul = el('ul'), line = el('p', 'note', '');
  list.forEach((f, n) => {
    const li = el('li'), t = el('div', 't');
    let thumb = null; if (f.preview) { thumb = el('span'); li.append(thumb); }
    t.append(el('b', '', f.name), el('small', '', f.too_big ? "Too big for the phone's browser" : f.kind + ', ' + size(f.size))); li.append(t);
    if (!f.too_big && !f.done) {
      const b = el('button', 'hit'); b.type = 'button'; b.setAttribute('aria-label', 'Download ' + f.name); b.append(svg(ICON.download, 20));
      b.addEventListener('click', () => download(n, f, b, line)); li.append(b);
    }
    ul.append(li); if (thumb) preview(n, f, thumb);
  });
  if (list.some((f) => f.too_big)) line.textContent = big;
  m.replaceChildren(el('h1', 'first', list.length + ' files'), el('p', '', size(total) + ' in total'), ul, line, note);
}

function number(n) {
  const title = 'Choose ' + n + ' on the computer'; document.title = title;
  m.replaceChildren(el('div', 'pic big', String(n)), el('h1', '', title),
    el('p', '', 'The computer shows three numbers. After you choose this one, the Download button appears here.'),
    el('p', 'note', "Don't want a file from this computer? Close this page."));
}

// Ask what to show, again and again. The computer answers when there is something new. A file on its way
// in decides for itself how it ends: nothing here takes its place while it runs.
const idle = async () => { while (getting) await new Promise((r) => setTimeout(r, 500)); };
async function watch() {
  let failures = 0;
  while (!stop) {
    let state;
    try { state = await (await ask('state', { have })).answer(); failures = 0; } catch (_) {
      if (++failures < 3) { await new Promise((r) => setTimeout(r, 1000)); continue; }
      if (getting) { await idle(); failures = 0; continue; }
      if (!kept) message('This code has stopped', 'The connection to the computer ended.', 'Ask for a new code and scan it.');
      return;
    }
    if (state.state === 'gone') await idle();
    if (state.state === have) continue;
    have = state.state;
    if (have === 'number') number(state.number);
    else if (have === 'files') files(state);
    else { stop = true; if (!kept) gone(state.why); return; }
  }
}

function typed(wrong) {
  document.title = 'Send to phone';
  const input = el('input'), go = el('button', 'btn', 'Go on'), line = el('p', 'note', wrong ? "That key doesn't fit. Check the letters under the code." : '');
  input.type = 'text'; input.autocapitalize = 'none'; input.autocomplete = 'off'; input.spellcheck = false; input.setAttribute('aria-label', 'Key');
  go.type = 'button'; go.addEventListener('click', () => start(input.value, true));
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') start(input.value, true); });
  m.replaceChildren(el('h1', 'first', 'Type the key'), el('p', '', 'It is under the code on the computer.'), input, go, line);
}

async function start(text, byHand) {
  const key = Array.from(text.toLowerCase()).filter((c) => ALPHABET.includes(c)).join('');
  if (key.length !== 20) return typed(byHand || text.length > 0);
  let why;
  try { why = await hello(key); } catch (_) { why = 'stopped'; }
  if (why === 'key') return typed(true);
  if (why) return gone(why);
  watch();
}

if (!window.fetch || !window.Blob || !window.crypto || !crypto.getRandomValues || !window.ReadableStream || !window.TextEncoder) {
  message("This browser can't open the encrypted file", 'Update it or use another browser.', '');
} else {
  const fragment = location.hash.slice(1);
  // The key leaves the address bar at once. It may still be in the history of the app that scanned the code.
  try { history.replaceState(null, '', location.pathname); } catch (_) {}
  start(fragment, false);
}
