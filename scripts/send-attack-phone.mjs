// The phone in scripts/test-send-attack.py: headless Chromium opening the real page over plain HTTP
// on a name that is not "localhost", so it is an insecure context, as on a phone.
//   node send-attack-phone.mjs URL OUTDIR CLICKS [KEY_TO_TYPE]
// Needs playwright-core on NODE_PATH and a Chromium in NIZHO_ATTACK_CHROMIUM.
import { createRequire } from 'module';
import fs from 'fs';
import path from 'path';
import crypto from 'crypto';
const require = createRequire(import.meta.url);
const { chromium } = require('playwright-core');
const [url, out, clicks, typed] = process.argv.slice(2);
const exe = process.env.NIZHO_ATTACK_CHROMIUM;
const say = (k, v) => console.log(k + ' ' + JSON.stringify(v));
const ctx = await chromium.launchPersistentContext(path.join(out, 'profile'), { executablePath: exe, acceptDownloads: true,
  downloadsPath: path.join(out, 'dl'), args: ['--host-resolver-rules=MAP phone.test 127.0.0.1'] });
const page = ctx.pages()[0] || await ctx.newPage();
let saved = null, pending = [];
page.on('download', (d) => pending.push((async () => {
  const to = path.join(out, 'saved.bin'); await d.saveAs(to);
  const data = fs.readFileSync(to);
  saved = { name: d.suggestedFilename(), size: data.length, sha256: crypto.createHash('sha256').update(data).digest('hex'), starts: data.subarray(0, 24).toString('latin1') };
})()));
const errors = []; page.on('pageerror', (e) => errors.push(String(e)));
await page.goto(url);
const text = () => page.evaluate(() => document.body.innerText);
const result = async (why) => {
  await Promise.all(pending);
  say('RESULT', { why, secure: await page.evaluate(() => [window.isSecureContext, typeof (crypto.subtle)]), address: page.url(), text: (await text()).replace(/\s+/g, ' ').trim(), saved, errors });
  await ctx.close(); process.exit(0);
};
try {
  if (typed) { await page.waitForSelector('input', { timeout: 8000 }); await page.fill('input', typed); await page.click('button.btn'); }
  await page.waitForFunction(() => /Choose \d\d on the computer/.test(document.title) || (document.querySelector('h1.first') && !document.querySelector('input')), null, { timeout: 10000 });
  const n = /Choose (\d\d)/.exec(await page.title());
  if (!n) await result('no number');
  say('NUMBER', Number(n[1]));
  await page.waitForFunction(() => document.querySelector('button.btn') && !/Choose/.test(document.title) || document.querySelector('h1.first'), null, { timeout: 15000 });
  for (let i = 0; i < Number(clicks); i++) {
    if (!await page.$('button.btn:not([disabled])')) break;
    const before = await text();
    await page.click('button.btn');
    await page.waitForFunction((b) => { const t = document.body.innerText; return t !== b && !/Getting the file/.test(t); }, before, { timeout: 30000 });
    // The page tells the computer first and asks the browser to save after its answer, or after two seconds without one.
    for (let t = 0; t < 40 && !pending.length && /whole file arrived/.test(await text()); t++) await page.waitForTimeout(100);
    await page.waitForTimeout(700);
  }
  await result('done');
} catch (e) { errors.push(String(e)); await result('gave up'); }
