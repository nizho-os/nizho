#!/usr/bin/env python3
"""The KWin script nizho-crest-cover tells Crest and the privacy dots which screens a full-screen window
covers and how far down the top bar reaches on each (0 while it is hidden).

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
const all=[w];workspace.windowList=()=>all;workspace.screens.forEach((s,i)=>s.geometry={x:1920*i,y:i?200:0,width:1920,height:1080});
vm.runInNewContext(fs.readFileSync(process.argv[2],'utf8'),{workspace,callDBus});
// the bars: every value is a whole number, each program hears each change once
const heard=[];const take=()=>{const c=calls.splice(0);heard.push(...c.filter(x=>x[3]==='BarChanged'));return c.filter(x=>x[3]==='SetCovered')};
const bars=()=>{take();const b=heard.splice(0);assert(b.every(x=>Number.isInteger(x[5])));assert.equal(b.filter(x=>x[0]==='org.nizho.Crest').length*2,b.length);return b.filter(x=>x[0]==='org.nizho.Crest').map(x=>x[4]+' '+x[5]).join(', ')};

const both=(o,c)=>['org.nizho.Crest','org.nizho.PrivacyIndicator'].every(n=>last.some(x=>x[0]===n&&x[2]===n&&x[3]==='SetCovered'&&x[4]===o&&x[5]===c));
let last=take();assert(both('eDP-1',false)&&both('HDMI-A-1',false));
w.fullScreen=true;w.fullScreenChanged.fire();last=take();assert.equal(last.length,2);assert(both('eDP-1',true));
w.fullScreenChanged.fire();assert.equal(take().length,0);
owners['org.nizho.PrivacyIndicator']=':1.9';w.minimizedChanged.fire();last=take();assert.equal(last.length,2);assert(last.every(x=>x[0]==='org.nizho.PrivacyIndicator'));
workspace.currentDesktop='d2';workspace.currentDesktopChanged.fire();last=take();assert(both('eDP-1',false));
workspace.currentDesktop='d1';w.minimized=true;workspace.currentDesktopChanged.fire();assert.equal(take().length,0);
w.minimized=false;w.minimizedChanged.fire();last=take();assert(both('eDP-1',true));
workspace.windowActivated.fire(w);assert.equal(take().length,4);
const dock=(o,y,h,cls)=>Object.assign(win(o,false),{output:workspace.screens.find(s=>s.name===o),dock:true,hidden:false,resourceClass:cls||'plasmashell',frameGeometry:{x:0,y,width:1920,height:h},hiddenChanged:sig(),frameGeometryChanged:sig()});
const add=d=>{all.push(d);workspace.windowAdded.fire(d);return d};
heard.length=0;const bar=add(dock('eDP-1',0,36));assert.equal(bars(),'eDP-1 36');
bar.hidden=true;bar.hiddenChanged.fire();assert.equal(bars(),'eDP-1 0');bar.hiddenChanged.fire();assert.equal(bars(),'');
bar.hidden=false;bar.frameGeometry.height=41.6;bar.hiddenChanged.fire();assert.equal(bars(),'eDP-1 42');
// not a top bar: at the bottom, upright, another program's; a screen that starts lower has its own top
add(dock('eDP-1',1040,40));add(dock('eDP-1',0,36,'waybar'));const up=dock('eDP-1',0,1080);up.frameGeometry.width=40;add(up);assert.equal(bars(),'');
const second=add(dock('HDMI-A-1',200,36));assert.equal(bars(),'HDMI-A-1 36');
// two at one edge: the hidden one counts
const extra=dock('eDP-1',0,30);extra.hidden=true;add(extra);assert.equal(bars(),'eDP-1 0');
all.splice(all.indexOf(extra),1);all.splice(all.indexOf(second),1);workspace.windowRemoved.fire();assert.equal(bars(),'eDP-1 42, HDMI-A-1 0');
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
        source = DOTS.read_text()
        for method, change in (("SetCovered", "s.covered.insert"), ("BarChanged", ".bars.insert")):
            body = source.split(f'"{method}" =>', 1)[1]
            self.assertLess(body.index("if !is_kwin(&conn, sender)"), body.index(change))


if __name__ == "__main__":
    unittest.main()
