#!/usr/bin/env python3
"""The KWin script nizho-crest-cover tells Crest and the privacy dots which screens a full-screen window covers.

Runs the script's real logic against a pretend KWin (needs node, skipped without it).
"""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MAIN = ROOT / "desktop/nizho-crest/kwin-script/contents/code/main.js"
DOTS = ROOT / "nizho-shell/nizho-privacy-dots/src/main.rs"
NODE = shutil.which("node") or shutil.which("nodejs")

HARNESS = r"""
const fs=require('fs'),vm=require('vm'),assert=require('assert');
function sig(){const f=[];return{connect:g=>f.push(g),fire:(...a)=>f.forEach(g=>g(...a))}}
const calls=[];let owners={'org.nizho.Crest':':1.5','org.nizho.PrivacyIndicator':':1.6'};
const win=(o,fs)=>({fullScreen:fs,minimized:false,output:{name:o},onAllDesktops:false,desktops:['d1'],activities:[],fullScreenChanged:sig(),minimizedChanged:sig(),outputChanged:sig(),desktopsChanged:sig(),activitiesChanged:sig()});
const w=win('eDP-1',false);
const workspace={currentDesktop:'d1',currentActivity:'a',screens:[{name:'eDP-1'},{name:'HDMI-A-1'}],windowList:()=>[w],windowAdded:sig(),windowRemoved:sig(),windowActivated:sig(),currentDesktopChanged:sig(),currentActivityChanged:sig(),screensChanged:sig()};
const callDBus=(s,p,i,m,...a)=>{if(m==='GetNameOwner'){const cb=a[1];cb(owners[a[0]]);return}calls.push([s,p,i,m,...a])};
vm.runInNewContext(fs.readFileSync(process.argv[2],'utf8'),{workspace,callDBus});
const take=()=>calls.splice(0);const both=(o,c)=>['org.nizho.Crest','org.nizho.PrivacyIndicator'].every(n=>last.some(x=>x[0]===n&&x[2]===n&&x[3]==='SetCovered'&&x[4]===o&&x[5]===c));
let last=take();assert(both('eDP-1',false)&&both('HDMI-A-1',false));
w.fullScreen=true;w.fullScreenChanged.fire();last=take();assert.equal(last.length,2);assert(both('eDP-1',true));
w.fullScreenChanged.fire();assert.equal(take().length,0);
owners['org.nizho.PrivacyIndicator']=':1.9';w.minimizedChanged.fire();last=take();assert.equal(last.length,2);assert(last.every(x=>x[0]==='org.nizho.PrivacyIndicator'));
workspace.currentDesktop='d2';workspace.currentDesktopChanged.fire();last=take();assert(both('eDP-1',false));
workspace.currentDesktop='d1';w.minimized=true;workspace.currentDesktopChanged.fire();assert.equal(take().length,0);
w.minimized=false;w.minimizedChanged.fire();last=take();assert(both('eDP-1',true));
workspace.windowActivated.fire(w);assert.equal(take().length,4);
console.log('cover script OK');
"""


class CrestCover(unittest.TestCase):
    @unittest.skipUnless(NODE, "node is not installed")
    def test_both_programs_hear_about_covered_screens(self):
        with tempfile.TemporaryDirectory() as tmp:
            harness = Path(tmp) / "harness.js"
            harness.write_text(HARNESS)
            done = subprocess.run([NODE, str(harness), str(MAIN)], capture_output=True, text=True, timeout=30)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("cover script OK", done.stdout)

    def test_the_dots_only_believe_kwin(self):
        body = DOTS.read_text().split('"SetCovered" =>', 1)[1].split('"UnknownMethod"', 1)[0]
        self.assertLess(body.index("if !is_kwin(&conn, sender)"), body.index("s.covered.insert"))


if __name__ == "__main__":
    unittest.main()
