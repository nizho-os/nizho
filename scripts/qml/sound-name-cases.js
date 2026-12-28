.pragma library

// What a sound device is called, and which screen outputs are left out. One table for the two places that decide it:
// Settings (nizho-shell/nizho-sound/src/graph.rs) and the quick settings (tst_menu_backend.qml). Kept as plain JSON.
// ports: [type, PipeWire's words, plugged in: yes, no or unknown]; the first is the one in use. name "" = not listed.
var CASES = [
    { "what": "a laptop whose sound card has a profile for each part", "outputs": true, "devices": [
        { "node": "out.HiFi__HDMI1__sink", "bus": "pci", "full": "Maker Lake cAVS HDMI / DisplayPort 1 Output (Stereo)", "ports": [["hdmi", "HDMI / DisplayPort 1 Output", "no"]], "name": "" },
        { "node": "out.HiFi__HDMI2__sink", "bus": "pci", "full": "Maker Lake cAVS HDMI / DisplayPort 2 Output (Stereo)", "ports": [["hdmi", "HDMI / DisplayPort 2 Output", "yes"]], "name": "Screen, HDMI 2" },
        { "node": "out.HiFi__HDMI3__sink", "bus": "pci", "full": "Maker Lake cAVS HDMI / DisplayPort 3 Output (Stereo)", "ports": [["hdmi", "HDMI / DisplayPort 3 Output", "unknown"]], "name": "Screen, HDMI 3" },
        { "node": "out.HiFi__Speaker__sink", "bus": "pci", "full": "Maker Lake cAVS Speaker", "ports": [["speaker", "Speaker", "unknown"]], "default": true, "name": "Built-in speakers" } ] },
    { "what": "its microphones: one is built in, the other is the socket", "outputs": false, "devices": [
        { "node": "in.HiFi__Mic1__source", "bus": "pci", "full": "Maker Lake cAVS Digital Microphone", "ports": [["mic", "Digital Microphone", "unknown"]], "name": "Built-in microphone" },
        { "node": "in.HiFi__Mic2__source", "bus": "pci", "full": "Maker Lake cAVS Stereo Microphone", "ports": [["mic", "Stereo Microphone", "no"]], "name": "Microphone socket" } ] },
    { "what": "two microphones that are both built in", "outputs": false, "devices": [
        { "node": "in.a", "bus": "pci", "full": "Maker Internal Stereo Microphone", "ports": [["mic", "Internal Stereo Microphone", "unknown"]], "name": "Built-in microphone, stereo" },
        { "node": "in.b", "bus": "pci", "full": "Other Digital Microphone", "ports": [["mic", "Digital Microphone", "unknown"]], "name": "Built-in microphone, digital" } ] },
    { "what": "one output for speakers and headphones, headphones plugged in", "outputs": true, "devices": [
        { "node": "out.analog-stereo", "bus": "pci", "full": "Maker HD Audio Controller Analog Stereo", "ports": [["headphones", "Headphones", "yes"], ["speaker", "Speakers", "unknown"]], "name": "Headphones" } ] },
    { "what": "the screen output in use stays, also without a screen", "outputs": true, "devices": [
        { "node": "out.hdmi-stereo", "bus": "pci", "full": "Maker HDMI Audio Digital Stereo (HDMI)", "ports": [["hdmi", "HDMI / DisplayPort", "no"]], "default": true, "name": "Screen, HDMI 1" } ] },
    { "what": "the same port on two cards", "outputs": true, "devices": [
        { "node": "out.card2.hdmi", "bus": "pci", "full": "Other Digital Stereo (HDMI)", "ports": [["hdmi", "HDMI / DisplayPort", "yes"]], "name": "Screen, HDMI 1 (2)" },
        { "node": "out.card1.hdmi", "bus": "pci", "full": "Maker Digital Stereo (HDMI)", "ports": [["hdmi", "HDMI / DisplayPort", "yes"]], "name": "Screen, HDMI 1" } ] },
    { "what": "USB and Bluetooth devices keep their product's name", "outputs": true, "devices": [
        { "node": "out.usb-headset", "bus": "usb", "full": "Kural USB Headset Analog Stereo", "ports": [["headphones", "Headphones", "unknown"]], "name": "Kural USB Headset Analog Stereo" },
        { "node": "out.usb-dock-hdmi", "bus": "usb", "full": "Kural Dock HDMI", "ports": [["hdmi", "HDMI / DisplayPort", "no"]], "name": "Kural Dock HDMI" },
        { "node": "bluez_output.1", "bus": "bluetooth", "full": "Mullai Buds", "ports": [["headphones", "Headphone", "yes"]], "name": "Mullai Buds" },
        { "node": "bluez_output.2", "bus": "bluetooth", "full": "Mullai Buds", "ports": [["headphones", "Headphone", "yes"]], "name": "Mullai Buds (2)" } ] },
    { "what": "another part keeps PipeWire's word, and one without a port its description", "outputs": true, "devices": [
        { "node": "out.a", "bus": "pci", "full": "Maker Controller Analog Stereo", "ports": [["line", "Line Out", "yes"]], "name": "Line Out" },
        { "node": "out.b", "bus": "pci", "full": "Maker Controller Pro", "ports": [], "name": "Maker Controller Pro" } ] }
]
