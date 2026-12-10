"""Run a synthetic verification through a deployed Register AI endpoint."""

import argparse
import datetime as dt
import hashlib
import json
import sys
from urllib.parse import urlsplit

from verify_workflow import Client, run_workflow


def audit_digest(bundle):
    encoded = json.dumps(bundle, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("url", help="HTTPS origin of the deployed server")
    parser.add_argument("--case", type=int, help="Check a previously approved test case without making changes")
    parser.add_argument("--sha256", help="Expected audit hash from the first run")
    args = parser.parse_args()
    url = urlsplit(args.url)
    if url.scheme != "https" or not url.hostname or url.path not in ("", "/") or url.username or url.query or url.fragment:
        parser.error("Use the server's HTTPS origin without a path or credentials.")
    if bool(args.case) != bool(args.sha256):
        parser.error("Supply both --case and --sha256 for the persistence check.")
    base = args.url.rstrip("/")
    accounts = json.load(sys.stdin)
    auditor = Client(base)
    health = auditor.request("/health")
    assert health == {"status": "ready", "version": "1.0.0"}, health
    assert auditor.request("/api/config") == {"demo": False}
    if args.case:
        auditor.login(**accounts["auditor"])
        bundle = auditor.request(f"/api/cases/{args.case}/export")
        assert audit_digest(bundle) == args.sha256
        report = auditor.request(f"/api/cases/{args.case}/verification")
        assert report["final_status"] == "approved"
        print(f"Verified persistent case {args.case} and {report['revisions_checked']} revisions after restart.")
        return

    assert len({account["name"] for account in accounts.values()}) == 3
    _, bundle = run_workflow(base, accounts, "Uji deploy v1 · " + dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"))
    print(json.dumps({"case": bundle["case"]["id"], "revisions": len(bundle["audit"]), "sha256": audit_digest(bundle)}))


if __name__ == "__main__":
    main()
