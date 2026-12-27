.pragma library
// How much goes through a network card, and who wants to know. NetworkManager keeps one refresh rate for each
// card, for everyone, so there is one count here for the whole desktop: a page that closes late, or the same
// menu on a second screen, never switches off what another page still needs.
//
// SPDX-License-Identifier: GPL-3.0-or-later

var holders = {}                            // card -> how many want it

function hold(card) { holders[card] = (holders[card] || 0) + 1 }
// True when nobody is left: only then may the rate go back to 0.
function release(card) {
    if (--holders[card] > 0) return false
    delete holders[card]
    return true
}

// --- the speed of one card ---
// Bytes arrive once in every `pace` ms, and only when they changed. "In use" starts at 10 KB/s and ends after two
// quiet readings under 5 KB/s, so that a line about it does not come and go.
var START = 10000, STOP = 5000              // bytes a second

function meter(now) {
    return { began: now, known: false, heard: false, active: false, down: 0, up: 0, quiet: 0,
             rx: { seen: -1, at: now, rate: 0 }, tx: { seen: -1, at: now, rate: 0 } }
}
function feed(way, bytes, now, pace) {
    if (bytes === way.seen) return
    // The first number only starts the count: it may hold all that went through while nobody was counting.
    // 0 is no number yet: KDE writes it before the first one, and a card in use has always moved something.
    var taken = Math.min(pace, Math.max(pace / 2, now - way.at)) / 1000
    way.rate = way.seen <= 0 || bytes < way.seen ? 0 : (bytes - way.seen) / taken
    way.fed = way.seen > 0
    way.seen = bytes
    way.at = now
}
// Once in every `pace` ms. True when what is shown has changed.
function read(m, now, pace) {
    var before = [m.known, m.heard, m.active, m.down, m.up].join()
    // No news for longer than one reading: nothing goes through.
    ;[m.rx, m.tx].forEach(function (way) { if (now - way.at > 1.5 * pace) way.rate = 0 })
    m.known = m.known || !!m.rx.fed || !!m.tx.fed || now - m.began > 2.5 * pace
    m.heard = m.heard || m.rx.seen > 0 || m.tx.seen > 0
    var most = Math.max(m.rx.rate, m.tx.rate)
    m.quiet = most < STOP ? m.quiet + 1 : 0
    if (most >= START) m.active = true
    else if (m.quiet >= 2) m.active = false
    // The first quiet reading changes nothing yet.
    if (!(m.active && m.quiet)) { m.down = m.rx.rate; m.up = m.tx.rate }
    return before !== [m.known, m.heard, m.active, m.down, m.up].join()
}
