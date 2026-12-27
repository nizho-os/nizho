#!/usr/bin/env python3
"""The signature policy for the tool that splits a test image into layers.

    split-policy.py REPOSITORY KEYFILE < policy.json > policy-for-the-tool.json

The tool runs from the default image, whose policy takes images of REPOSITORY only with the
release signature. An earlier test image carries the candidate signature. This changes the key
of that one repository and nothing else: a signature is still required.
"""
import json
import sys


def with_key(policy, repository, key):
    rules = policy["transports"]["docker"][repository]
    if [r["type"] for r in rules] != ["sigstoreSigned"]:
        raise SystemExit(f"{repository}: expected one rule that requires a signature")
    rules[0] = {"type": "sigstoreSigned", "keyPath": key, "signedIdentity": rules[0]["signedIdentity"]}
    return policy


if __name__ == "__main__":
    json.dump(with_key(json.load(sys.stdin), sys.argv[1], sys.argv[2]), sys.stdout, indent=2)
