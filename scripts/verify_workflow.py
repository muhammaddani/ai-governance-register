"""Exercise the HTTP workflow and confirm that the register survives a restart."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import contextlib
import datetime as dt
import http.cookiejar
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request


@contextlib.contextmanager
def server(binary, data_path):
    process = subprocess.Popen(
        [str(binary), "demo"],
        env={**os.environ, "AI_REGISTER_DB": str(data_path), "AI_REGISTER_PORT": "0"},
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    messages = queue.Queue()
    threading.Thread(target=lambda: messages.put(process.stdout.readline()), daemon=True).start()
    try:
        ready = messages.get(timeout=20).strip()
        if not ready.startswith("Local: http://127.0.0.1:"):
            raise RuntimeError(f"Unexpected startup response: {ready!r}")
        yield ready.removeprefix("Local: ")
    finally:
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
        process.stdout.close()


class Client:
    def __init__(self, base):
        self.base = base
        self.cookies = http.cookiejar.CookieJar()
        self.open = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.cookies))

    def request(self, path, *, method="GET", body=None, expected=200, intent=True, headers=None):
        headers = dict(headers or {})
        if intent and method != "GET":
            headers["X-Registry-Intent"] = "write"
        data = None
        if body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(body).encode()
        request = urllib.request.Request(self.base + path, data=data, headers=headers, method=method)
        try:
            response = self.open.open(request, timeout=12)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            payload = response.read()
            self.status, self.headers = response.status, response.headers
            allowed = expected if isinstance(expected, tuple) else (expected,)
            assert response.status in allowed, (method, path, response.status, expected, payload)
            return json.loads(payload) if payload else None

    def login(self, name, password=None):
        data = self.request("/api/session", method="POST", body={"username": name, "password": password if password is not None else f"demo-{name}-2026"})
        if self.base.startswith("https://"):
            assert any(cookie.name == "registry_session" and cookie.secure for cookie in self.cookies)
        return data

    def action(self, case, command, expected=200):
        return self.request(
            f"/api/cases/{case['id']}/actions",
            method="POST",
            body={"revision": case["revision"], "command": command},
            expected=expected,
        )


def run_workflow(endpoint, accounts=None, test_title="Uji register dokumen pelanggan"):
    owner, reviewer, auditor = (Client(endpoint) for _ in range(3))
    accounts = accounts or {
        role: {"name": name, "password": None}
        for role, name in (("requester", "pengaju"), ("reviewer", "peninjau"), ("auditor", "auditor"))
    }
    owner.request("/api/cases", expected=401)
    if endpoint.startswith("http://"):
        owner.request("/health", headers={"Host": "unexpected.invalid"}, expected=421)
    owner.request("/api/session", method="POST", intent=False, body={"username": "pengaju", "password": "demo-pengaju-2026"}, expected=403)
    owner.request("/api/session", method="POST", body={}, headers={"Origin": "https://unexpected.invalid"}, expected=403)
    assert owner.login(**accounts["requester"])["role"] == "requester"
    assert reviewer.login(**accounts["reviewer"])["role"] == "reviewer"
    assert auditor.login(**accounts["auditor"])["role"] == "auditor"

    fields = {
        "title": test_title,
        "department": "Operasi",
        "system": "Asisten internal",
        "purpose": "Menyusun ringkasan untuk diverifikasi staf.",
        "data_class": "restricted",
        "automation": "advice",
        "impact": {"area": "general", "influence": "none", "vulnerable_groups": False},
    }
    auditor.request("/api/cases", method="POST", body=fields, expected=403)
    reviewer.request("/api/cases", method="POST", body=fields, expected=403)
    unanswered = {key: value for key, value in fields.items() if key != "impact"}
    owner.request("/api/cases", method="POST", body=unanswered, expected=400)
    case = owner.request("/api/cases", method="POST", body=fields, expected=201)
    assert case["risk"] == "high" and case["status"] == "draft" and case["revision"] == 1
    assert case["missing_controls"] == case["required_controls"] and len(case["required_controls"]) == 3

    case = owner.action(case, {"type": "add_evidence", "control": "data_protection", "label": "Bukti awal", "reference": "QA-INITIAL"})
    case = owner.action(case, {"type": "edit", "fields": {**fields, "purpose": "Merangkum dokumen untuk tim verifikasi."}})
    assert not case["evidence"] and len(case["missing_controls"]) == 3
    case = owner.action(case, {"type": "submit"})
    review_date = (dt.datetime.now(dt.timezone.utc).date() + dt.timedelta(days=90)).isoformat()
    approve = {"type": "approve", "note": "Kontrol sudah ditinjau.", "review_on": review_date}
    owner.action(case, approve, expected=403)
    reviewer.action(case, approve, expected=400)
    case = reviewer.action(case, {"type": "request_changes", "note": "Lengkapi seluruh bukti kontrol."})
    assert case["status"] == "changes_requested"

    case = owner.action(case, {"type": "add_evidence", "control": "data_protection", "label": "Rujukan salah", "reference": "QA-WITHDRAWN"})
    case = owner.action(case, {"type": "withdraw_evidence", "index": 0, "note": "Versi dokumen sudah usang."})
    assert not case["evidence"] and len(case["missing_controls"]) == 3
    for kind in ("data_protection", "human_oversight", "evaluation"):
        case = owner.action(case, {"type": "add_evidence", "control": kind, "label": f"Bukti {kind}", "reference": f"QA-{kind}"})
    assert not case["missing_controls"]
    old_revision = case
    case = owner.action(case, {"type": "submit"})
    owner.action(old_revision, {"type": "submit"}, expected=409)
    auditor.action(case, approve, expected=403)
    second_reviewer = Client(endpoint)
    second_reviewer.login(**accounts["reviewer"])
    def approve_concurrently(client):
        return client.action(case, approve, expected=(200, 409))
    with ThreadPoolExecutor(max_workers=2) as worker:
        decisions = list(worker.map(approve_concurrently, [reviewer, second_reviewer]))
    assert sum(result.get("status") == "approved" for result in decisions) == 1
    assert sum("error" in result for result in decisions) == 1
    case = next(result for result in decisions if result.get("status") == "approved")
    assert case["status"] == "approved" and case["review_on"] == review_date and case["revision"] == 12
    path = f"/api/cases/{case['id']}"
    exported = auditor.request(path + "/export")
    assert exported["schema_version"] == 2
    assert [event["revision"] for event in exported["audit"]] == list(range(1, 13))
    assert exported["audit"][2]["action"] == "updated" and exported["audit"][2]["note"]
    withdrawn = next(event for event in exported["audit"] if event["action"] == "evidence_withdrawn")
    assert withdrawn["evidence"]["reference"] == "QA-WITHDRAWN" and withdrawn["note"]
    assert exported["audit"][-1]["actor"]["role"] == "reviewer"
    verify = "/api/audit/verify"
    report = auditor.request(verify, method="POST", body=exported)
    assert report["revisions_checked"] == 12 and report["impact_assessed"]
    assert auditor.request(path + "/verification") == report
    reviewer.request(path + "/verification", expected=403)
    auditor.request("/api/cases/99999/verification", expected=404)
    owner.request(verify, method="POST", body=exported, expected=403)
    corrupt = json.loads(json.dumps(exported))
    corrupt["audit"][-1]["actor"]["role"] = "auditor"
    auditor.request(verify, method="POST", body=corrupt, expected=422)
    owner.request("/api/session", method="DELETE", expected=204)
    owner.request("/api/cases", expected=401)
    return path, exported


def verify_login_limit(endpoint):
    """Guess passwords until accounts are limited. This blocks them, so use a disposable server."""

    def attempt(username, password="salah-sekali-2026"):
        client = Client(endpoint)
        body = client.request(
            "/api/session", method="POST", body={"username": username, "password": password}, expected=(200, 401, 429, 503)
        )
        return client.status, body, client.headers

    # A faster answer would reveal that an account does not exist. The fastest of three is least noisy.
    def seconds(username):
        started = time.perf_counter()
        assert attempt(username)[0] == 401
        return time.perf_counter() - started

    timings = [(seconds("tanpa-akun"), seconds("auditor")) for _ in range(3)]
    unknown, known = map(min, zip(*timings))
    assert 0.5 < unknown / known < 2, timings

    owner = Client(endpoint)
    owner.login("pengaju")
    # A successful login starts the count again.
    for _ in range(2):
        assert [attempt("pengaju")[0] for _ in range(4)] == [401] * 4
        assert attempt("pengaju", "demo-pengaju-2026")[0] == 200

    # The answers must not reveal whether an account exists.
    answers = {}
    for name in ("pengaju", "tidak-ada"):
        answers[name] = [attempt(name)[:2] for _ in range(6)]
        assert [status for status, _ in answers[name]] == [401] * 5 + [429], answers[name]
    assert answers["pengaju"] == answers["tidak-ada"]

    # The correct password is refused as well. Otherwise guessing could simply go on.
    for name in ("pengaju", "  pengaju "):
        status, body, headers = attempt(name, "demo-pengaju-2026")
        assert status == 429 and "15 menit" in body["error"], (status, body)
        assert 840 < int(headers["Retry-After"]) <= 900, headers["Retry-After"]
        assert "Set-Cookie" not in headers
    assert owner.request("/api/session")["username"] == "pengaju"
    assert attempt("auditor", "demo-auditor-2026")[0] == 200

    # Parallel requests get no extra guesses.
    def guess_until_limited(_):
        refused = 0
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            status = attempt("peninjau")[0]
            if status == 429:
                return refused
            refused += status == 401
            if status == 503:  # all password workers are busy
                time.sleep(0.02)
        raise AssertionError("The account was never limited")

    with ThreadPoolExecutor(max_workers=8) as worker:
        assert sum(worker.map(guess_until_limited, range(8))) == 5


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="ai-register-qa-") as temporary:
        storage = Path(temporary) / "qa.redb"
        with server(binary, storage) as endpoint:
            path, original = run_workflow(endpoint)
        export_file = Path(temporary) / "audit.json"
        export_file.write_text(json.dumps(original), encoding="utf-8")
        verified = subprocess.run([str(binary), "verify-audit", str(export_file)], check=True, capture_output=True, text=True)
        assert json.loads(verified.stdout)["revisions_checked"] == len(original["audit"])
        tampered = {**original, "case": {**original["case"], "status": "retired"}}
        export_file.write_text(json.dumps(tampered), encoding="utf-8")
        rejected = subprocess.run([str(binary), "verify-audit", str(export_file)], capture_output=True, text=True)
        assert rejected.returncode != 0
        with server(binary, storage) as endpoint:
            auditor = Client(endpoint)
            auditor.login("auditor")
            assert auditor.request(path + "/export") == original
            reviewer = Client(endpoint)
            reviewer.login("peninjau")
            item = reviewer.request(path)["case"]
            updated = reviewer.action(item, {"type": "reopen", "note": "Mulai peninjauan berkala."})
            assert updated["status"] == "in_review" and updated["review_on"] is None
        with server(binary, Path(temporary) / "login.redb") as endpoint:
            verify_login_limit(endpoint)
    print("HTTP workflow passed: access roles, evidence, concurrent decisions, audit verification, restart, re-review, and login limits.")


if __name__ == "__main__":
    main()

