// The built page script (web/page.js) run in node with a stand-in for the browser's page, against the
// real page program. It answers one question without a browser: if the phone cannot keep the file,
// does its page still tell the computer "arrived"? (It must not: keep first, then report.)
//   node send-page-order.mjs PAGE_JS http://127.0.0.1:PORT KEY keep|lose|away|still|hang|tap
// "away": from the press on Download on, the computer takes no new connection, as when the port has closed.
// The file that is on its way arrives all the same, five seconds later.
// "still": once the browser is asked to save, the page gets no further answer, as behind a question of Safari.
// "hang": the computer takes the file's question and answers nothing after it. "tap": the same, and the person
// presses Save the file at once; prints TWICE if the page then asks for the saving a second time.
// Prints NUMBER n, then KEPT or LOST when the page has tried to keep the file.
import fs from 'fs';
import vm from 'vm';
const [script, base, key, mode] = process.argv.slice(2);
const say = (line) => console.log(line);
let pressed = false, still = false, saved = 0;

class Element {
  constructor(tag) { this.tag = tag; this.children = []; this.listeners = {}; this.attributes = {}; this.className = ''; this.textContent = ''; this.parent = null; }
  get classList() { const e = this; return { contains: (c) => e.className.split(' ').includes(c), add: (c) => { e.className += ' ' + c; } }; }
  take(nodes) { for (const n of nodes) if (n instanceof Element) n.parent = this; return nodes; }
  append(...nodes) { this.children.push(...this.take(nodes)); }
  replaceChildren(...nodes) { this.children = this.take(nodes); }
  replaceWith(node) { const at = this.parent.children.indexOf(this); node.parent = this.parent; this.parent.children[at] = node; }
  setAttribute(name, value) { this.attributes[name] = value; }
  addEventListener(name, f) { (this.listeners[name] ||= []).push(f); }
  click() { if (this.tag === 'a' && this.download) { saved++; if (mode !== 'tap') say('KEPT'); still = mode === 'still'; } for (const f of this.listeners.click || []) f({}); }
  find(test) { if (test(this)) return this; for (const c of this.children) { const got = c instanceof Element && c.find(test); if (got) return got; } return null; }
  get text() { return this.textContent + this.children.map((c) => (c instanceof Element ? c.text : String(c))).join(' '); }
}

const main = new Element('main');
globalThis.window = globalThis;
globalThis.document = { title: '', getElementById: () => main, createElement: (t) => new Element(t), createElementNS: (_, t) => new Element(t) };
globalThis.location = { hash: '#' + key, pathname: '/' };
globalThis.history = { replaceState() {} };
const real = globalThis.fetch;
let asked = 0, cut;
const closed = new Promise((_, no) => { cut = no; });
closed.catch(() => {});
globalThis.fetch = async (path, how) => {
  if (still) return new Promise(() => {});
  if (mode === 'hang' || mode === 'tap') return pressed && asked++ > 0 ? new Promise(() => {}) : real(base + path, how);
  if (mode !== 'away') return real(base + path, how);
  if (!pressed) return Promise.race([real(base + path, how), closed]);
  if (asked++ > 0) throw new TypeError('connection refused');
  const got = await real(base + path, how), whole = new Uint8Array(await got.arrayBuffer());
  await new Promise((r) => setTimeout(r, 5000));
  return new Response(whole, { status: got.status });
};
if (mode === 'lose') URL.createObjectURL = () => { say('LOST'); throw new Error('no room to keep the file'); };
else URL.createObjectURL = () => 'blob:stand-in';

vm.runInThisContext(fs.readFileSync(script, 'utf8'), { filename: 'page.js' });

let told = false;
setInterval(() => {
  const number = main.find((e) => /\bbig\b/.test(e.className));
  if (number && !told) { told = true; say('NUMBER ' + number.textContent); }
  const button = main.find((e) => e.tag === 'button' && e.listeners.click);
  if (button && !pressed && told) { pressed = true; button.click(); cut(new TypeError('connection reset')); }
  const link = main.find((e) => e.tag === 'a' && e.download);
  if (mode === 'tap' && link && !saved) { link.click(); setTimeout(() => say(saved === 1 ? 'KEPT' : 'TWICE'), 3500); }
  if (/code has stopped|didn't arrive whole/.test(main.text)) { say('PAGE ' + main.text.slice(0, 80)); process.exit(0); }
}, 50);
setTimeout(() => process.exit(3), 60000);
