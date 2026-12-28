#!/usr/bin/env python3
"""The rules for publishing Nizho: what a version is called, when `latest` may move, how to go back.

    release.py names          name this build and make sure the names are free
    release.py publish        move `latest` to the image this run tested, or say why not
    release.py find-version   look up the version typed into "Put a version back"
    release.py pause          open the issue that stops publishing
    release.py put-back       move `latest` to that version
    release.py watch          retry a failed weekly run once; open or close the alarm issue
    release.py check-signature   is the image DIGEST signed with a key installed computers trust?

Called by image.yml, disk.yml, put-back.yml and watch.yml, see docs/RELEASE-GATE.md. All input comes in as environment
variables and is checked here, so nothing a person typed ever becomes part of a shell line. Whatever cannot be
found out (registry or GitHub does not answer) is an error, never a yes. The decide_* functions are pure; the
tests are in scripts/test-release.py.

Tags used on the registry, besides `latest`:
    44.YYYYMMDD.N      one build. N is the run's number, .2 and up is added when the run was started again
    sha-abcdef0.N      the same build, by commit
    published-VERSION  the build passed the start test and was cleared to become `latest`
    withdrawn-DIGEST   `latest` was taken away from this image by "Put a version back" (64 hex characters)
Exit codes: 0 done, or nothing to do and the reason is in the summary; 1 an error; 2 wrong arguments.
"""
import datetime
import hashlib
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
IMAGE = "ghcr.io/nizho-os/nizho"
REPOSITORY = "nizho-os/nizho"
# The public keys installed computers trust. Either one is enough. The second is the spare key, see docs/KEY-ROTATION.md;
# without that file there is one key.
KEYS = ("cosign.pub", "cosign-backup.pub")
PAUSED = "updates-paused"
ALARM = "updates-alarm"
LABELS = {PAUSED: ("d93f0b", "While an issue with this label is open, no update is published"),
          ALARM: ("b60205", "Opened by the Watch workflow: updates stopped, or latest is not as it should be")}
BOT = "github-actions[bot]"
# A tested image is published in the days after its test, or not at all: a run started again weeks later
# must not bring old packages back.
MAX_TEST_AGE = datetime.timedelta(days=3)
# A failed weekly run is started again only while it is fresh.
MAX_RETRY_AGE = datetime.timedelta(days=2)

VERSION = re.compile(r"[0-9]{2}\.(20[0-9]{6})(?:\.([1-9][0-9]{0,6})(?:\.([1-9][0-9]?))?)?")
DIGEST = re.compile(r"sha256:[0-9a-f]{64}")


class Stop(Exception):
    """Something is wrong or cannot be found out. The job fails and nothing is published."""


# ---- names ------------------------------------------------------------------------------------

def parse_version(text):
    """(date, run, attempt) of a version, for comparing, or None. Before 24 December 2026 there was no run."""
    m = VERSION.fullmatch(text) if isinstance(text, str) else None
    if not m:
        return None
    try:
        datetime.datetime.strptime(m.group(1), "%Y%m%d")
    except ValueError:
        return None
    return int(m.group(1)), int(m.group(2) or 0), int(m.group(3) or 1)


def make_names(fedora, now, run, attempt, sha):
    """The version and the sha tag. Run number and attempt together never repeat, so the names don't either."""
    if not re.fullmatch(r"[0-9]{2}", fedora) or not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise Stop("bad Fedora version or commit")
    if not re.fullmatch(r"[1-9][0-9]{0,6}", run) or not re.fullmatch(r"[1-9][0-9]?", attempt):
        raise Stop("bad run number or attempt")
    tail = run + ("" if attempt == "1" else "." + attempt)
    return f"{fedora}.{now:%Y%m%d}.{tail}", f"sha-{sha[:7]}.{tail}"


def digest_of(text):
    if not isinstance(text, str) or not DIGEST.fullmatch(text):
        raise Stop("not an image digest")
    return text


def withdrawn_tag(digest):
    return "withdrawn-" + digest_of(digest).split(":")[1]


def parse_time(text):
    """A registry or GitHub time. Fractions of a second are dropped; Python takes only some lengths of them."""
    m = re.fullmatch(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.\d+)?Z", text or "")
    if not m:
        raise Stop("a time from the registry or GitHub could not be read")
    return datetime.datetime.fromisoformat(m.group(1)).replace(tzinfo=datetime.timezone.utc)


# ---- decisions --------------------------------------------------------------------------------

def decide_publish(now, built, tested, new, latest, tags, paused):
    """('publish' | 'skip', reason). new and latest are {digest, created}. Raises Stop when something is off."""
    digest_of(built)
    if tested != built:
        raise Stop("the start test did not test this image")
    if new["digest"] != built:
        raise Stop("the version's name points to another image than the one built in this run")
    if paused:
        return "skip", f"updates are paused by issue #{paused['number']}; close it to start them again"
    if withdrawn_tag(built) in tags:
        return "skip", "this image was put aside with \"Put a version back\" and is not published again"
    if latest["digest"] == built:
        return "skip", "`latest` is this image already"
    if now - new["created"] > MAX_TEST_AGE:
        return "skip", f"this image is older than {MAX_TEST_AGE.days} days; start a new run instead"
    if new["created"] <= latest["created"]:
        return "skip", "`latest` is newer than this image"
    return "publish", "tested in this run and newer than `latest`"


def decide_put_back(version, tags, digest=None):
    """None when this version may become `latest` again; raises Stop with the reason otherwise. digest: its image,
    once it is known."""
    parsed = parse_version(version)
    if not parsed:
        raise Stop("that is not a version. It looks like 44.20270125.310 (see the list on the package page)")
    if version not in tags:
        raise Stop("there is no such version")
    # Versions without a run number are from before the start test. Each of them was `latest` once.
    if parsed[1] and "published-" + version not in tags:
        raise Stop("that version never passed the start test, so it was never given to anyone. "
                   "Choose one that has a tag beginning with published-")
    if digest and withdrawn_tag(digest) in tags:
        raise Stop("that version was taken back once itself. Choose another one. If it was taken back by mistake, "
                   f"delete the tag {withdrawn_tag(digest)[:22]}... on the package page first")


def decide_watch(now, run, latest_created, paused, max_days, odd=()):
    """{'retry': run id or None, 'problems': [text], 'waiting': True while it is too early to say all is well}.
    odd: what is wrong with the image itself, see odd_about."""
    limit = datetime.timedelta(days=max_days)
    problems, retry, waiting = list(odd), None, False
    if paused:
        # The version put back may be old, and that is meant. A forgotten pause is what must be noticed.
        if now - parse_time(paused["created_at"]) > limit:
            problems.append(f"Updates have been paused for more than {max_days} days by issue #{paused['number']}.")
        return {"retry": None, "problems": problems, "waiting": True}
    if now - latest_created > limit:
        problems.append(f"The version people get was built on {latest_created:%d %B %Y}, more than {max_days} days ago.")
    if run and run["status"] != "completed":
        waiting = True
    elif run and run["conclusion"] != "success" and latest_created < parse_time(run["created_at"]):
        # A newer image published since then (by hand, "publish now") settles it.
        if run["conclusion"] == "failure" and run["run_attempt"] == 1 \
                and now - parse_time(run["created_at"]) < MAX_RETRY_AGE:
            retry = run["id"]
        elif run["conclusion"] == "failure" and run["run_attempt"] >= 2:
            problems.append(f"The scheduled Image run failed twice: {run['html_url']}")
        else:
            problems.append(f"The scheduled Image run failed, was cancelled or ran out of time: {run['html_url']}")
    return {"retry": retry, "problems": problems, "waiting": waiting}


# ---- the outside world ------------------------------------------------------------------------

def env(name):
    value = os.environ.get(name, "")
    if not value:
        raise Stop(f"{name} is not set")
    return value


def tool(*argv, data=None, tries=3):
    """Run a program without a shell. Read-only calls are tried again, a server can have a bad minute."""
    for left in range(tries - 1, -1, -1):
        try:
            done = subprocess.run(argv, input=data, capture_output=True, timeout=600)
        except (OSError, subprocess.TimeoutExpired) as e:
            raise Stop(f"{argv[0]}: {e.__class__.__name__}") from e
        if done.returncode == 0:
            return done.stdout
        if left:
            time.sleep(float(os.environ.get("NIZHO_RELEASE_WAIT", "15")))
    raise Stop(f"{' '.join(argv[:2])} failed: {done.stderr.decode(errors='replace').strip()[-400:]}")


def api(path, method="GET", fields=None, tries=3):
    argv = ["gh", "api", "-X", method, f"repos/{REPOSITORY}/{path}"]
    if fields is None:
        return json.loads(tool(*argv, tries=tries) or b"null")
    return json.loads(tool(*argv, "--input", "-", data=json.dumps(fields).encode(), tries=tries) or b"null")


def tags_now():
    return set(json.loads(tool("skopeo", "list-tags", f"docker://{IMAGE}"))["Tags"])


def digest_at(tag):
    return "sha256:" + hashlib.sha256(tool("skopeo", "inspect", "--raw", f"docker://{IMAGE}:{tag}")).hexdigest()


def image_at(tag):
    """{digest, created} of a tag, read so that both belong to the same image even if the tag moves."""
    digest = digest_at(tag)
    config = json.loads(tool("skopeo", "inspect", "--config", f"docker://{IMAGE}@{digest}"))
    return {"digest": digest, "created": parse_time(config.get("created"))}


def check_signature(digest):
    """Stops unless one of the trusted keys signed this image."""
    keys = [ROOT / name for name in KEYS if (ROOT / name).exists()]
    for left in range(2, -1, -1):
        for key in keys:
            try:
                tool("cosign", "verify", "--key", str(key), f"{IMAGE}@{digest_of(digest)}", tries=1)
                return key.name
            except Stop as e:
                why = e
        if left:
            time.sleep(float(os.environ.get("NIZHO_RELEASE_WAIT", "15")))
    raise Stop(f"no good signature with {' or '.join(k.name for k in keys)}: {why}")


def point(tag, digest):
    """Make a tag name this image, and read it back."""
    tool("skopeo", "copy", "--preserve-digests", f"docker://{IMAGE}@{digest_of(digest)}", f"docker://{IMAGE}:{tag}")
    if digest_at(tag) != digest:
        raise Stop(f"{tag} does not name the expected image after the change; look at the registry")


def open_issue(label, author=None):
    """The oldest open issue with this label. Only people we gave access, and our workflows, can set labels (triage access is enough)."""
    found = [i for i in api(f"issues?state=open&labels={label}&sort=created&direction=asc&per_page=100")
             if author is None or i["user"]["login"] == author]
    return found[0] if found else None


def make_labels():
    there = {l["name"] for l in api("labels?per_page=100")}
    for label, (colour, text) in LABELS.items():
        if label not in there:
            api("labels", "POST", {"name": label, "color": colour, "description": text}, tries=1)


def make_issue(title, body, label):
    make_labels()
    issue = api("issues", "POST", {"title": title, "body": body, "labels": [label]}, tries=1)
    if label not in {l["name"] for l in issue["labels"]}:
        raise Stop(f"issue #{issue['number']} was opened without the label {label}; add it by hand")
    return issue


def version_of(digest, tags):
    """The version that names this image, looking at the newest ones only, or 'unknown'."""
    for tag in sorted((t for t in tags if parse_version(t)), key=parse_version, reverse=True)[:20]:
        if digest_at(tag) == digest:
            return tag
    return "unknown"


def odd_about(digest, tags):
    """What is wrong with the image people get, as a list of sentences. Whoever moved `latest`, it must be signed, and
    it must have been cleared by the publish job, or be from before the start test (a date without a run number)."""
    wrong = []
    try:
        check_signature(digest)
    except Stop:
        wrong.append("The signature of `latest` could not be confirmed. Computers refuse an image without a good one.")
    if withdrawn_tag(digest) in tags:
        wrong.append("`latest` is a version that was taken back.")
    cleared = [t for t in tags if t.startswith("published-") and parse_version(t[len("published-"):])]
    cleared += [t for t in tags if (parse_version(t) or (0, 1))[1] == 0]
    if not any(digest_at(t) == digest for t in sorted(cleared, key=lambda t: parse_version(t.split("-")[-1]), reverse=True)):
        wrong.append(f"`latest` (`{digest}`) did not come through the start test. Was it moved by hand?")
    return wrong


def output(**values):
    path = os.environ.get("GITHUB_OUTPUT")
    lines = "".join(f"{k}={v}\n" for k, v in values.items())
    if path:
        with open(path, "a") as f:
            f.write(lines)
    print(lines, end="")


def tell(text):
    print(text)
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a") as f:
            f.write(text + "\n\n")


def only_on_main():
    if env("GITHUB_REPOSITORY") != REPOSITORY or env("GITHUB_REF") != "refs/heads/main":
        raise Stop("this runs only on main of " + REPOSITORY)


def utc_now():
    return datetime.datetime.now(datetime.timezone.utc)


# ---- commands ---------------------------------------------------------------------------------

def show_signature():
    digest = digest_of(env("DIGEST"))
    print(f"{IMAGE}@{digest} is signed with {check_signature(digest)}")


def names():
    fedora = re.search(r"^ARG FEDORA_VERSION=([0-9]+)$", (ROOT / "Containerfile").read_text(), re.M)
    version, sha_tag = make_names(fedora.group(1) if fedora else "", utc_now(), env("GITHUB_RUN_NUMBER"),
                                  env("GITHUB_RUN_ATTEMPT"), env("GITHUB_SHA"))
    taken = {version, sha_tag} & tags_now()
    if taken:
        raise Stop(f"{', '.join(sorted(taken))} exists already and is not overwritten")
    output(version=version, sha_tag=sha_tag)


def publish():
    only_on_main()
    manual = env("GITHUB_EVENT_NAME") == "workflow_dispatch" and os.environ.get("PUBLISH_NOW") == "true"
    if env("GITHUB_EVENT_NAME") != "schedule" and not manual:
        raise Stop("only the weekly runs and \"publish now\" publish")
    version, built, tested = env("VERSION"), digest_of(env("BUILT")), digest_of(env("TESTED"))
    if not parse_version(version):
        raise Stop("bad version")
    check_signature(built)
    # The pause is read last, right before the change.
    new, latest, tags = image_at(version), image_at("latest"), tags_now()
    answer, reason = decide_publish(utc_now(), built, tested, new, latest, tags, open_issue(PAUSED))
    if answer == "skip":
        tell(f"### Not published\n{version}: {reason}.")
        print(f"::warning title=Not published::{reason}")
        return
    point("published-" + version, built)
    point("latest", built)
    tell(f"### Published {version}\n`latest` was `{latest['digest']}`\n\n`latest` is `{built}`")


def find_version():
    only_on_main()
    version, tags = os.environ.get("PUT_BACK_VERSION", ""), tags_now()
    decide_put_back(version, tags)
    image, latest = image_at(version), digest_at("latest")
    digest, built = image["digest"], image["created"]
    decide_put_back(version, tags, digest)
    check_signature(digest)
    old = version_of(latest, tags)
    tell(f"### Put {version} back\n| | Version | Digest |\n|---|---|---|\n| `latest` now | {old} | `{latest}` |\n"
         f"| `latest` after this | {version} | `{digest}` |\n\n"
         f"{version} was built on {built:%d %B %Y}, {(utc_now() - built).days} days ago. Security fixes made since then "
         "are not in it. The signature is good.")
    output(version=version, digest=digest, old_version=old, old_digest=latest)


def checked_version(name):
    value = env(name)
    if value != "unknown" and not parse_version(value):
        raise Stop(f"{name} is not a version")
    return value


def pause():
    only_on_main()
    version, old = checked_version("VERSION"), checked_version("OLD_VERSION")
    digest, old_digest = digest_of(env("TO_DIGEST")), digest_of(env("OLD_DIGEST"))
    issue = open_issue(PAUSED)
    if issue:
        tell(f"Updates are paused already by issue #{issue['number']}.")
        return
    if digest == old_digest:
        what = f"`latest` was {version} already; nothing was taken back."
    else:
        what = f"Version {old} was taken back. New and existing computers get {version}."
    issue = make_issue(
        f"Updates are paused at version {version}",
        f"{what}\n\n"
        f"| | Version | Digest |\n|---|---|---|\n| Before | {old} | `{old_digest}` |\n"
        f"| Offered now | {version} | `{digest}` |\n\n"
        "While this issue is open with its label, no update is published, security fixes included. "
        "Close it when the cause is fixed on main. The next run on Monday or Thursday then publishes again.", PAUSED)
    tell(f"Updates are paused by issue #{issue['number']}.")


def put_back():
    only_on_main()
    version, digest, old_digest = env("VERSION"), digest_of(env("TO_DIGEST")), digest_of(env("OLD_DIGEST"))
    decide_put_back(version, tags_now(), digest)
    if digest_at(version) != digest:
        raise Stop("the version names another image than a minute ago")
    check_signature(digest)
    if not open_issue(PAUSED):
        raise Stop("no open issue pauses updates, so the next run would bring the other version back")
    # A run that was publishing meanwhile may have moved latest: put aside what is there now, too.
    for bad in sorted({old_digest, digest_at("latest")} - {digest}):
        point(withdrawn_tag(bad), bad)
    point("latest", digest)
    tell(f"### Done\n`latest` is {version}, `{digest}`. Computers get it at their next update check.")


def watch():
    only_on_main()
    days = os.environ.get("MAX_DAYS") or "9"
    if not re.fullmatch(r"[0-9]{1,2}", days):
        raise Stop("the number of days must be 0 to 99")
    make_labels()  # so that updates-paused can be picked by hand from the first day
    runs = api("actions/workflows/image.yml/runs?event=schedule&branch=main&per_page=1")["workflow_runs"]
    alarm = open_issue(ALARM, BOT)
    latest = image_at("latest")
    result = decide_watch(utc_now(), runs[0] if runs else None, latest["created"], open_issue(PAUSED), int(days),
                          odd_about(latest["digest"], tags_now()))
    if result["retry"]:
        api(f"actions/runs/{int(result['retry'])}/rerun-failed-jobs", "POST", tries=1)
        tell("The last weekly run failed. Its failed jobs were started once more.")
    if result["problems"]:
        for line in result["problems"]:
            print(f"::warning::{line}")
        if not alarm:
            alarm = make_issue("Updates need a look", "\n\n".join(result["problems"]) + "\n\n"
                               "What to do: docs/MAINTAINER.md. "
                               "This issue closes by itself when all is well again.", ALARM)
        tell(f"Alarm, issue #{alarm['number']}:\n" + "\n".join("- " + p for p in result["problems"]))
    elif alarm and not result["retry"] and not result["waiting"]:
        api(f"issues/{int(alarm['number'])}/comments", "POST", {"body": "All is well again."}, tries=1)
        api(f"issues/{int(alarm['number'])}", "PATCH", {"state": "closed"}, tries=1)
        tell(f"All is well again; issue #{alarm['number']} is closed.")
    else:
        tell("Nothing to report.")


COMMANDS = {"names": names, "publish": publish, "find-version": find_version, "pause": pause,
            "put-back": put_back, "watch": watch, "check-signature": show_signature}


def main(argv):
    if len(argv) != 2 or argv[1] not in COMMANDS:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        COMMANDS[argv[1]]()
    except (Stop, KeyError, TypeError, ValueError) as e:
        # One line, without line breaks a server's answer could use to write other workflow commands.
        text = " ".join(str(e).split()) if isinstance(e, Stop) else f"unexpected answer ({e.__class__.__name__})"
        print(f"::error::{text}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
