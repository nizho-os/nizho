# Nizho documentation

Facts, plans, and ideas are kept **separate** here, and every document has
exactly one job. Nothing slowly becomes "the roadmap."

## The map

| Document | Its one job |
|----------|-------------|
| [`../HISTORY.md`](HISTORY.md) | **What happened** — the story and its turning points |
| [`DECISIONS.md`](DECISIONS.md) | **Why** it happened — architectural decision records |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | **How it works** — the component map and reasoning |
| [`THREAT-MODEL.md`](THREAT-MODEL.md) | **What we defend against** — and what we don't |
| [`INSTALLATION-ARCHITECTURE.md`](INSTALLATION-ARCHITECTURE.md) | **How it gets onto disk** — delivery strategy |
| [`BUILDING.md`](BUILDING.md) | **How to build it** — source → image → VM |
| [`TESTING.md`](TESTING.md) | **How we verify** — doctrine, QA harnesses, budgets |
| [`EVIDENCE.md`](EVIDENCE.md) | **How claims are labelled** — status, test kind, build family |
| [`FIX-IT.md`](FIX-IT.md) | **Fix it without help** — the computer does not do what it should, sorted by what you see |
| [`PRINT-THIS.md`](PRINT-THIS.md) | **Two lists for paper** — before you install, and to keep beside the computer |
| [`RECOVERY.md`](RECOVERY.md) | **What going back restores** and which failures the boot checks catch |
| [`CONTACTS.md`](CONTACTS.md) | **What this computer contacts**: who is asked, when, what is sent, how to turn it off |
| [`PORTS.md`](PORTS.md) | **Which ports are open**, and how to open one for a web server or a phone test |
| [`DESKFLOW.md`](DESKFLOW.md) | **One keyboard and mouse for two computers** with Deskflow (not tried by us yet) |
| [`VPN.md`](VPN.md) | **Company VPNs** — which kinds can be set up |
| [`NOT-WORKING-YET.md`](NOT-WORKING-YET.md) | **What is missing or not tested** — a plain list |
| [`PASSWORD-RESET.md`](PASSWORD-RESET.md) | **A forgotten password** — steps not tested yet |
| [`KEY-ROTATION.md`](KEY-ROTATION.md) | **The signing key** — how it is kept today, and the plan for changing it (not done yet) |
| [`RELEASE-GATE.md`](RELEASE-GATE.md) | **How an image becomes `latest`** — the start test, the rules, and how to prove them |
| [`BUILD-ATTESTATION.md`](BUILD-ATTESTATION.md) | **Where an image comes from**: how anyone can look up the commit and workflow that built it |
| [`LEFT-OUT-PARTS.md`](LEFT-OUT-PARTS.md) | **When a part of ours no longer fits Fedora or KDE** — it is left out and updates go on |
| [`MAINTAINER.md`](MAINTAINER.md) | **What to click** — publish, pause, put a version back |
| [`DP1-EXIT-CRITERIA.md`](DP1-EXIT-CRITERIA.md) | **When we shipped DP1** — the gate it had to pass |
| [`RELEASE-NOTES-DP1.md`](RELEASE-NOTES-DP1.md) | **What's in DP1** — and its honest known issues |
| [`../CHANGELOG.md`](../CHANGELOG.md) | **What changed** — release by release |
| [`TESTED-LAPTOPS.md`](TESTED-LAPTOPS.md) | **Which laptops have had an install** — recorded facts only |
| [`FIELD-NOTES.md`](FIELD-NOTES.md) | **What using it feels like** — the experiential lens |
| [`DP2.md`](DP2.md) | **Facts already merged** since DP1 (queued for the next build) |
| [`FUTURE-CONSIDERATIONS.md`](FUTURE-CONSIDERATIONS.md) | **Ideas** — candidate work, committed to nothing |
| [`RELIABILITY-NIZHO-PULSE.md`](RELIABILITY-NIZHO-PULSE.md) | **A candidate reliability layer** — nizho-pulse, committed to nothing |
| [`../nizho-design-system/README.md`](../desktop/nizho-design-system/README.md) | **The design system** — tokens, motion, components |

Deep-dive findings from earlier phases live at the repo root:
[`../PHASE3-FINDINGS.md`](PHASE3-FINDINGS.md) (integrity & boot hardening),
[`../PHASE4-SANDBOX.md`](PHASE4-SANDBOX.md) (browser sandbox proof).

## How an idea becomes a release

The point of the separation is a pipeline, not a pile. Ideas don't jump
straight into a release; they earn their way there through real use:

```
idea → FUTURE-CONSIDERATIONS.md → daily use → FIELD-NOTES.md
     → a pattern (it recurs) → DECISIONS.md → DP2.md (merged) → release
```

An idea that appears once in `FIELD-NOTES.md` is an observation. One that
appears repeatedly is a candidate. Only candidates that survive real use — and
get a decision recorded — become merged facts in `DP2.md` and ship. This is how
the project stays focused: **release scope is shaped by experience, not by
speculation.**

## Reading status and historical evidence

“Configured” means the relevant setting was found in place at the recorded
check. It does not mean “you are protected,” anonymous, or immune to attack.
Missing/stale checks are unknown; source tests do not validate a booted image.
DP1 screenshots are historical and outdated for the Fedora 44 candidate,
especially the dashboard score and inferred DNS-coverage report. See
[release validation](RELEASE-VALIDATION.md) and the [threat model](THREAT-MODEL.md).
