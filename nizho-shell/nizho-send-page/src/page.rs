//! The one page the phone gets. It is the same for everyone and holds nothing about the files:
//! the script (web/page.src.js, built into web/page.js) takes the key from the #part of the
//! address, agrees a session with the page program, and shows what arrives sealed. Texts and
//! measures are those of the approved pictures (nizho-os design-sources/send-to-phone: make.py).

const CSS: &str = "\
:root{color-scheme:light dark;--bg:#fff;--hi:#111;--lo:#5c5c5c;--raised:#f6f7f9;--ui:#e3e6ea;--sub:#eceff3}\
@media(prefers-color-scheme:dark){:root{--bg:#17191d;--hi:#f1f1f1;--lo:#a6a6a6;--raised:#1b1d22;--ui:#2a2d34;--sub:#22252b}}\
*{box-sizing:border-box;margin:0;padding:0}\
body{background:var(--bg);color:var(--hi);font-family:'Inter Variable',Inter,system-ui,sans-serif;-webkit-font-smoothing:antialiased}\
main{max-width:328px;margin:0 auto;padding:20px;display:flex;flex-direction:column}\
.pic{width:100%;aspect-ratio:1;border-radius:10px;overflow:hidden;box-shadow:0 0 0 1px var(--ui);background:var(--raised);display:grid;place-items:center;color:var(--lo)}\
.pic img{display:block;width:100%;height:100%;object-fit:cover}\
.big{color:var(--hi);font-size:min(152px,42vw);line-height:1;font-weight:600;letter-spacing:-4px;font-variant-numeric:tabular-nums}\
h1{font-size:20px;line-height:28px;font-weight:600;margin-top:16px;overflow-wrap:anywhere}\
h1.first{margin-top:0}\
p{font-size:14px;line-height:20px;color:var(--lo)}\
.btn{height:48px;border-radius:24px;background:var(--hi);color:var(--bg);font-size:16px;font-weight:600;display:flex;align-items:center;justify-content:center;gap:8px;margin-top:20px;text-decoration:none}\
.note{margin-top:16px;font-size:13px;line-height:19px}\
ul{list-style:none;border-top:1px solid var(--ui);border-bottom:1px solid var(--ui);margin-top:14px}\
li{display:flex;align-items:center;gap:12px;min-height:68px;border-bottom:1px solid var(--sub)}\
li:last-child{border-bottom:0}\
li img{width:60px;height:44px;object-fit:cover;border-radius:6px}\
li .t{flex:1;min-width:0;overflow-wrap:anywhere}\
li b{display:block;font-size:15px;line-height:20px;font-weight:600}\
li small{font-size:13px;line-height:18px;color:var(--lo)}\
.hit{width:44px;height:44px;display:grid;place-items:center;color:var(--hi);flex:none;background:none;border:0}\
button.btn{width:100%;border:0;font-family:inherit}\
.btn[disabled]{opacity:.5}\
input{width:100%;height:48px;margin-top:16px;border-radius:12px;border:2px solid var(--ui);background:transparent;color:var(--hi);font:16px ui-monospace,monospace;padding:0 12px}\
.pic svg{width:112px;height:112px}";


/// Built from web/page.src.js and the pinned noble libraries by web/build.sh.
const SCRIPT: &str = include_str!("../web/page.js");

/// If the main script cannot even be read by an old browser, this one still runs and says so.
const OLD: &str = "setTimeout(function(){if(!window.nzStarted){var m=document.getElementById('m');\
m.textContent='This browser can\\'t open the encrypted file. Update it or use another browser.'}},3000)";

pub fn shell(nonce: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<link rel=\"icon\" href=\"data:,\"><title>Send to phone</title>\
<style nonce=\"{nonce}\">{CSS}</style></head><body><main id=\"m\">\
<noscript><h1 class=\"first\">Turn on JavaScript</h1><p>Turn on JavaScript in this browser to get the file.</p></noscript>\
</main><script nonce=\"{nonce}\">{OLD}</script><script nonce=\"{nonce}\">{SCRIPT}</script></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_holds_no_script_from_outside_and_does_not_end_its_own_tag() {
        let page = shell("abc");
        assert_eq!(page.matches("<script").count(), 2);
        assert_eq!(page.matches("</script").count(), 2);
        // The only address in it is the name of the SVG format, which is never fetched.
        assert_eq!(SCRIPT.matches("http://").count(), SCRIPT.matches("http://www.w3.org/2000/svg").count());
        assert!(!SCRIPT.contains("eval(") && !SCRIPT.contains("https://") && !SCRIPT.contains("localStorage"));
    }
}
