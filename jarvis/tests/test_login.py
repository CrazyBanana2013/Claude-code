"""Anmeldung mit Benutzername + Passwort (app/login.py, POST /api/login, Sitzungen)."""

from __future__ import annotations

import asyncio
import base64
import hashlib
import json
import logging
import os
import sys
import threading
import unicodedata

import anyio
import pytest
import yaml

from app import login
from app.auth import SECRETS_HEADER, Lockout, SecretsUnreadable, load_or_create_token
from tests.conftest import LAN_IP, client_for

pytestmark = pytest.mark.anyio

USER = "Tony"
PASSWORD = "Stark-Industries-1"
DAY = 24 * 3600
T0 = 1_800_000_000.0
ANDROID_UA = (
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) "
    "Chrome/129.0.0.0 Mobile Safari/537.36"
)
POSIX = sys.platform != "win32"


@pytest.fixture(autouse=True)
def fast_scrypt(monkeypatch):
    """Nur in Tests: kleines N für NEU erzeugte Hashes (die Prüfung nimmt immer die Werte aus dem Hash)."""
    monkeypatch.setattr(login, "SCRYPT_N", 2**8)


@pytest.fixture
def scrypt_calls(monkeypatch):
    calls: list[tuple] = []
    real = login._scrypt

    def spy(*args, **kwargs):
        calls.append(args)
        return real(*args, **kwargs)

    monkeypatch.setattr(login, "_scrypt", spy)
    return calls


def secrets_file(factory):
    return factory.tmp_path / "secrets.yaml"


def sessions_file(factory):
    return factory.tmp_path / "state" / login.SESSIONS_FILE


def set_login(factory, username: str = USER, password: str = PASSWORD) -> str:
    stored = login.hash_password(password)
    login.write_login(secrets_file(factory), username, stored)
    return stored


async def post_login(app, username=USER, password=PASSWORD, ip=LAN_IP, headers=None):
    async with client_for(app, ip=ip) as c:
        return await c.post("/api/login", json={"username": username, "password": password}, headers=headers)


async def get_tools(app, token, ip=LAN_IP):
    async with client_for(app, ip=ip, token=token) as c:
        return await c.get("/api/tools")


def use_clock(app, start: float = T0) -> list[float]:
    now = [start]
    app.state.sessions.clock = lambda: now[0]
    return now


def stored_sessions(factory) -> dict:
    return json.loads(sessions_file(factory).read_text(encoding="utf-8"))


# --------------------------------------------------------------------------------------------
# Passwort-Hash
# --------------------------------------------------------------------------------------------
def test_production_parameters_are_owasp_values(monkeypatch):
    monkeypatch.undo()  # ohne die Test-Beschleunigung
    assert (login.SCRYPT_N, login.SCRYPT_R, login.SCRYPT_P) == (2**17, 8, 1)
    assert (login.SALT_BYTES, login.HASH_BYTES) == (16, 32)
    assert login.SCRYPT_MAXMEM >= 128 * 8 * (2**17 + 2) + 128 * 8
    assert (login.MAX_N, login.MAX_R, login.MAX_P) == (2**20, 16, 4)


def test_real_parameters_hash_and_verify(monkeypatch):
    monkeypatch.undo()
    stored = login.hash_password(PASSWORD)
    assert stored.startswith("scrypt$131072$8$1$")
    assert login.verify_password(PASSWORD, stored)
    assert not login.verify_password(PASSWORD + "!", stored)


def test_hash_format_and_verify():
    stored = login.hash_password(PASSWORD)
    parts = stored.split("$")
    assert len(parts) == 6 and parts[:4] == ["scrypt", str(2**8), "8", "1"]
    assert "=" not in stored
    salt = base64.urlsafe_b64decode(parts[4] + "=" * (-len(parts[4]) % 4))
    digest = base64.urlsafe_b64decode(parts[5] + "=" * (-len(parts[5]) % 4))
    assert len(salt) == 16 and len(digest) == 32
    assert digest == hashlib.scrypt(PASSWORD.encode(), salt=salt, n=2**8, r=8, p=1, dklen=32)
    assert login.verify_password(PASSWORD, stored)
    assert not login.verify_password(PASSWORD.lower(), stored)
    assert not login.verify_password("", stored)
    assert login.hash_password(PASSWORD) != stored  # eigenes Salt pro Hash


def test_password_is_not_trimmed_but_unicode_normalized():
    stored = login.hash_password(PASSWORD)
    assert not login.verify_password(" " + PASSWORD, stored)
    assert not login.verify_password(PASSWORD + " ", stored)
    composed = unicodedata.normalize("NFC", "Passwört-über-123")
    decomposed = unicodedata.normalize("NFD", composed)
    assert composed != decomposed
    assert login.verify_password(decomposed, login.hash_password(composed))


def test_malformed_hashes_rejected_without_hashing(scrypt_calls):
    good = login.hash_password(PASSWORD)
    scrypt_calls.clear()
    _, n, r, p, salt, digest = good.split("$")

    def build(n=n, r=r, p=p, salt=salt, digest=digest):
        return f"scrypt${n}${r}${p}${salt}${digest}"

    def b64(raw: bytes) -> str:
        return base64.urlsafe_b64encode(raw).decode().rstrip("=")

    bad = [
        "", "scrypt", None, 123, b"scrypt$256$8$1$x$y", good.replace("scrypt$", "bcrypt$"),
        good + "$extra", "$".join(good.split("$")[:5]), " " + good, good + "\n", good + "x" * 300,
        build(n="255"), build(n="1"), build(n="0"), build(n="-256"), build(n="0256"), build(n=str(2**21)),
        build(r="17"), build(r="0"), build(p="5"), build(p="0"), build(n="2**8"),
        build(salt="!!!!!!!!!!!!!!!!"), build(salt=salt + "=="), build(salt=b64(b"kurz")),
        build(digest=b64(b"x" * 8)), build(digest=b64(b"x" * 65)), build(digest=digest[:-1] + "+"),
    ]
    for stored in bad:
        assert login.parse_hash(stored) is None, stored
        assert login.verify_password(PASSWORD, stored) is False, stored
    assert scrypt_calls == []
    assert login.verify_password(None, good) is False  # type: ignore[arg-type]
    assert scrypt_calls == []


def test_parameters_beyond_memory_limit_fail_closed():
    # Innerhalb der Grenzen, aber mehr Speicher als hashlib erlaubt → False statt Ausnahme.
    stored = f"scrypt${2**20}$16$4${'A' * 22}${'A' * 43}"
    assert login.parse_hash(stored) is not None
    assert login.verify_password(PASSWORD, stored) is False


@pytest.mark.parametrize("name,expected", [
    ("Tony", "Tony"), ("  tony.stark_2-x  ", "tony.stark_2-x"), ("a" * 32, "a" * 32), ("tony\n", "tony"),
])
def test_validate_username_ok(name, expected):
    assert login.validate_username(name) == expected


@pytest.mark.parametrize("name", ["", "   ", "a" * 33, "Tö", "a b", "a/b", "tony@home", "to\nny", None, 5])
def test_validate_username_rejects(name):
    with pytest.raises(ValueError) as exc:
        login.validate_username(name)
    assert "Benutzername" in str(exc.value)


@pytest.mark.parametrize("password", ["12345678", " " * 8, "x" * 256, "ä" * 8, "😀" * 8])
def test_validate_password_ok(password):
    login.validate_password(password)


@pytest.mark.parametrize(
    "password,text", [("1234567", "mindestens 8"), ("x" * 257, "höchstens 256"), (None, "Text")]
)
def test_validate_password_rejects(password, text):
    with pytest.raises(ValueError, match=text):
        login.validate_password(password)


# --------------------------------------------------------------------------------------------
# secrets.yaml
# --------------------------------------------------------------------------------------------
def test_write_login_keeps_token_header_and_other_keys(tmp_path):
    path = tmp_path / "secrets.yaml"
    path.write_text(SECRETS_HEADER + "api_token: " + "t" * 43 + "\nanderes: 1\n", encoding="utf-8")
    stored = login.hash_password(PASSWORD)
    login.write_login(path, " Tony ", stored)
    text = path.read_text(encoding="utf-8")
    assert text.startswith(SECRETS_HEADER)
    data = yaml.safe_load(text)
    assert list(data) == ["api_token", "anderes", "login"]
    assert data["api_token"] == "t" * 43 and data["anderes"] == 1
    assert data["login"] == {"username": "Tony", "password_hash": stored}
    assert login.read_login(path) == {"username": "Tony", "password_hash": stored}
    assert PASSWORD not in text
    if POSIX:
        assert (path.stat().st_mode & 0o777) == 0o600
    assert sorted(p.name for p in tmp_path.iterdir()) == ["secrets.yaml"]  # keine Zwischendatei übrig
    # Ändern ersetzt nur den Login
    login.write_login(path, "Pepper", stored)
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert list(data) == ["api_token", "anderes", "login"] and data["login"]["username"] == "Pepper"


def test_write_login_without_file_then_token_is_added(tmp_path):
    path = tmp_path / "secrets.yaml"
    stored = login.hash_password(PASSWORD)
    login.write_login(path, USER, stored)
    token = load_or_create_token(path, announce=lambda _m: None)
    data = yaml.safe_load(path.read_text(encoding="utf-8"))
    assert data["api_token"] == token and data["login"]["password_hash"] == stored
    assert path.read_text(encoding="utf-8").startswith(SECRETS_HEADER)
    assert load_or_create_token(path, announce=lambda _m: None) == token


def test_remove_login(tmp_path):
    path = tmp_path / "secrets.yaml"
    assert login.remove_login(path) is False  # Datei fehlt
    token = load_or_create_token(path, announce=lambda _m: None)
    assert login.remove_login(path) is False
    login.write_login(path, USER, login.hash_password(PASSWORD))
    assert login.remove_login(path) is True
    assert login.remove_login(path) is False
    assert yaml.safe_load(path.read_text(encoding="utf-8")) == {"api_token": token}
    assert login.read_login(path) is None


@pytest.mark.parametrize("content", ["api_token: [kaputt\n", "- eine\n- liste\n"])
def test_unreadable_secrets_left_unchanged(tmp_path, content):
    path = tmp_path / "secrets.yaml"
    path.write_text(content, encoding="utf-8")
    before = path.read_bytes()
    stored = login.hash_password(PASSWORD)
    with pytest.raises(SecretsUnreadable) as exc:
        login.write_login(path, USER, stored)
    assert isinstance(exc.value, OSError) and "unverändert" in str(exc.value)
    with pytest.raises(OSError):
        login.remove_login(path)
    assert login.read_login(path) is None
    assert path.read_bytes() == before


def test_write_login_rejects_bad_input_without_touching_file(tmp_path):
    path = tmp_path / "secrets.yaml"
    load_or_create_token(path, announce=lambda _m: None)
    before = path.read_bytes()
    with pytest.raises(ValueError):
        login.write_login(path, "kein name", login.hash_password(PASSWORD))
    with pytest.raises(ValueError):
        login.write_login(path, USER, "klartext-passwort")
    assert path.read_bytes() == before


@pytest.mark.parametrize("entry", [
    "text", {"username": "a b", "password_hash": "HASH"}, {"username": USER},
    {"username": USER, "password_hash": "klartext"}, {"username": " Tony", "password_hash": "HASH"}, None,
])
def test_read_login_invalid_entries(tmp_path, entry):
    path = tmp_path / "secrets.yaml"
    stored = login.hash_password(PASSWORD)
    if isinstance(entry, dict):
        entry = {k: (stored if v == "HASH" else v) for k, v in entry.items()}
    path.write_text(yaml.safe_dump({"api_token": "t" * 43, "login": entry}), encoding="utf-8")
    assert login.read_login(path) is None


def test_broken_secrets_yaml_gives_clear_error(tmp_path):
    path = tmp_path / "secrets.yaml"
    path.write_text("api_token: [kaputt\n", encoding="utf-8")
    with pytest.raises(SecretsUnreadable, match="kein gültiges YAML"):
        load_or_create_token(path, announce=lambda _m: None)


# --------------------------------------------------------------------------------------------
# HTTP: /api/auth/info, /api/login
# --------------------------------------------------------------------------------------------
async def test_auth_info_follows_secrets_without_restart(factory):
    app, _ = factory()
    async with client_for(app) as c:
        assert (await c.get("/api/auth/info")).json() == {"login": False}
        set_login(factory)
        assert (await c.get("/api/auth/info")).json() == {"login": True}
        login.remove_login(secrets_file(factory))
        assert (await c.get("/api/auth/info")).json() == {"login": False}


async def test_login_without_setup_is_409_and_not_counted(factory, scrypt_calls):
    app, token = factory()
    for _ in range(7):
        r = await post_login(app)
        assert r.status_code == 409
        assert r.json()["ok"] is False
        assert "Kein Login eingerichtet" in r.json()["error"] and "setup_wizard login" in r.json()["error"]
    assert scrypt_calls == []
    assert (await get_tools(app, token)).status_code == 200


async def test_login_success_gives_working_session(factory):
    app, token = factory()
    set_login(factory)
    r = await post_login(app, headers={"User-Agent": ANDROID_UA})
    assert r.status_code == 200
    body = r.json()
    assert set(body) == {"ok", "token", "username", "expires_days"}
    assert body["ok"] is True and body["username"] == USER and body["expires_days"] == 90
    assert len(body["token"]) >= 43 and body["token"] != token
    assert r.headers["cache-control"] == "no-store"
    assert "set-cookie" not in r.headers  # nur Bearer-Header, keine Cookies (keine CSRF-Fläche)
    session = body["token"]
    async with client_for(app, token=session) as c:
        assert (await c.get("/api/tools")).status_code == 200
        status = (await c.get("/api/status")).json()
    assert status["auth"] == {"kind": "session", "username": USER}
    async with client_for(app, token=token) as c:
        assert (await c.get("/api/status")).json()["auth"] == {"kind": "token", "username": None}


async def test_username_is_case_insensitive_and_trimmed(factory):
    app, _ = factory()
    set_login(factory)
    r = await post_login(app, username="  tONY ")
    assert r.status_code == 200 and r.json()["username"] == USER
    assert (await post_login(app, password=PASSWORD.lower())).status_code == 401


async def test_unknown_name_and_wrong_password_look_the_same(factory, scrypt_calls):
    app, _ = factory()
    set_login(factory)
    scrypt_calls.clear()
    r1 = await post_login(app, username="Pepper")
    assert len(scrypt_calls) == 1
    r2 = await post_login(app, password="falsches-passwort")
    assert len(scrypt_calls) == 2
    assert r1.status_code == r2.status_code == 401
    assert r1.json() == r2.json() == {"ok": False, "error": "Name oder Passwort falsch."}
    # Dieselbe Arbeit: Salt und Parameter aus dem gespeicherten Hash, nur das Passwort unterscheidet sich.
    assert scrypt_calls[0][1:] == scrypt_calls[1][1:]


async def test_failed_logins_share_the_token_lockout(factory, scrypt_calls):
    app, token = factory()
    set_login(factory)
    ip = "192.168.1.77"
    for _ in range(3):
        assert (await get_tools(app, "x" * 43, ip=ip)).status_code == 401
    for _ in range(2):
        assert (await post_login(app, password="falsch-falsch", ip=ip)).status_code == 401
    scrypt_calls.clear()
    r = await post_login(app, ip=ip)  # richtiges Passwort, aber gesperrt → nicht einmal rechnen
    assert r.status_code == 429 and "Retry-After" in r.headers
    assert r.json()["ok"] is False and "Zu viele Fehlversuche" in r.json()["error"]
    assert scrypt_calls == []
    assert (await get_tools(app, token, ip=ip)).status_code == 429  # dieselbe Sperre wie für Tokens
    assert (await post_login(app, ip="192.168.1.78")).status_code == 200  # andere IP nicht betroffen


async def test_five_failed_logins_lock_and_expire(factory):
    app, token = factory()
    set_login(factory)
    now = [0.0]
    app.state.auth.lockout = Lockout(clock=lambda: now[0])  # wird zur Laufzeit nachgeschlagen
    for _ in range(5):
        assert (await post_login(app, password="falsch-falsch")).status_code == 401
    assert (await post_login(app)).status_code == 429
    assert (await get_tools(app, token)).status_code == 429
    now[0] = 61.0
    assert (await post_login(app)).status_code == 200
    assert (await get_tools(app, token)).status_code == 200


async def test_global_failed_login_budget(factory, scrypt_calls):
    app, token = factory()
    set_login(factory)
    now = [1000.0]
    app.state.login_budget.clock = lambda: now[0]
    session = (await post_login(app)).json()["token"]
    for i in range(21):  # 21 verschiedene IPs, also keine Sperre pro IP
        assert (await post_login(app, password="falsch-falsch", ip=f"192.168.2.{i + 1}")).status_code == 401
    scrypt_calls.clear()
    r = await post_login(app, ip="192.168.3.1")
    assert r.status_code == 429 and r.json()["ok"] is False
    assert "API-Token funktioniert weiter" in r.json()["error"]
    assert 1 <= int(r.headers["Retry-After"]) <= 15 * 60 + 1
    assert scrypt_calls == []
    assert (await get_tools(app, token, ip="192.168.3.1")).status_code == 200
    assert (await get_tools(app, session, ip="192.168.3.1")).status_code == 200
    now[0] += 15 * 60 + 1
    assert (await post_login(app, ip="192.168.3.1")).status_code == 200


async def test_twenty_failures_still_allow_an_attempt(factory):
    app, _ = factory()
    set_login(factory)
    app.state.login_budget.clock = lambda: 5.0
    for i in range(20):
        assert (await post_login(app, password="falsch-falsch", ip=f"192.168.2.{i + 1}")).status_code == 401
    assert (await post_login(app, ip="192.168.3.1")).status_code == 200


async def test_bad_requests_are_rejected_before_hashing(factory, scrypt_calls):
    app, token = factory()
    set_login(factory)
    scrypt_calls.clear()
    good = json.dumps({"username": USER, "password": PASSWORD})

    async def stream(size):
        for _ in range(size // 1000 + 1):
            yield b"x" * 1000

    async with client_for(app) as c:
        cases = [
            (415, dict(content=good)),  # kein Content-Type
            (415, dict(content=good, headers={"Content-Type": "text/plain"})),
            (415, dict(data={"username": USER, "password": PASSWORD})),
            (413, dict(json={"username": USER, "password": "x" * 5000})),
            (413, dict(content=stream(6000), headers={"Content-Type": "application/json"})),  # ohne Content-Length
            (422, dict(json={"username": USER, "password": PASSWORD, "remember": True})),
            (422, dict(json={"username": USER})),
            (422, dict(json={"username": USER, "password": 12345678})),
            (422, dict(json={"username": "", "password": PASSWORD})),
            (422, dict(json=[USER, PASSWORD])),
            (422, dict(content="{", headers={"Content-Type": "application/json"})),
            (422, dict(content="[" * 4000, headers={"Content-Type": "application/json"})),
            (422, dict(content=b'{"username": "\xff", "password": "x"}',
                       headers={"Content-Type": "application/json"})),
        ]
        for expected, kwargs in cases:
            r = await c.post("/api/login", **kwargs)
            assert r.status_code == expected, (expected, r.status_code, r.text)
            assert r.json()["ok"] is False and r.json()["error"]
    assert scrypt_calls == []
    assert (await get_tools(app, token)).status_code == 200  # nichts davon zählte als Fehlversuch
    async with client_for(app) as c:
        r = await c.post("/api/login", content=good, headers={"Content-Type": "application/json; charset=utf-8"})
        assert r.status_code == 200
        r = await c.post("/api/login", content='{"username": "Tony", "password": "\\ud800abcdefgh"}',
                         headers={"Content-Type": "application/json"})
        assert r.status_code in (401, 422)  # einzelnes Surrogat: nie ein 500


# --------------------------------------------------------------------------------------------
# Sitzungen
# --------------------------------------------------------------------------------------------
async def test_session_token_is_never_stored(factory):
    app, _ = factory()
    stored = set_login(factory)
    session = (await post_login(app, headers={"User-Agent": ANDROID_UA})).json()["token"]
    text = sessions_file(factory).read_text(encoding="utf-8")
    assert session not in text
    data = json.loads(text)
    key = hashlib.sha256(session.encode()).hexdigest()
    assert list(data["sessions"]) == [key]
    entry = data["sessions"][key]
    assert set(entry) == {"created", "last_used", "expires", "fp", "label"}
    assert entry["expires"] - entry["last_used"] == 90 * DAY
    assert entry["fp"] == login.login_fingerprint({"username": USER, "password_hash": stored})
    assert entry["label"] == "Chrome auf Android"
    assert LAN_IP not in text and PASSWORD not in text and stored not in text
    if POSIX:
        assert (sessions_file(factory).stat().st_mode & 0o777) == 0o600


@pytest.mark.parametrize("ua,label", [
    (ANDROID_UA, "Chrome auf Android"),
    ("Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) "
     "Version/17.5 Mobile/15E148 Safari/604.1", "Safari auf iPhone"),
    ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0 "
     "Safari/537.36 Edg/129.0", "Edge auf Windows"),
    ("Mozilla/5.0 (X11; Linux x86_64; rv:131.0) Gecko/20100101 Firefox/131.0", "Firefox auf Linux"),
    ("curl/8.5.0", "curl"),
    ("192.168.1.5 Spion", "Unbekanntes Gerät"),
    ("", "Unbekanntes Gerät"),
    ("x" * 500, "x" * 30),
])
def test_user_agent_summary(ua, label):
    assert login.summarize_user_agent(ua) == label
    assert len(login.summarize_user_agent(ua)) <= 60


async def test_logout_revokes_only_this_session(factory):
    app, token = factory()
    set_login(factory)
    first = (await post_login(app)).json()["token"]
    second = (await post_login(app)).json()["token"]
    async with client_for(app, token=first) as c:
        r = await c.post("/api/logout")
        assert r.status_code == 200 and r.json() == {"ok": True, "revoked": True}
        r = await c.get("/api/tools")
        assert r.status_code == 401 and r.json()["detail"] == "Sitzung abgelaufen. Bitte erneut anmelden."
        assert (await c.post("/api/logout")).status_code == 401
        # Ein beendeter Sitzungs-Token ist kein Rateversuch → keine Sperre
        for _ in range(10):
            assert (await c.get("/api/tools")).status_code == 401
    assert (await get_tools(app, token)).status_code == 200
    assert (await get_tools(app, second)).status_code == 200
    data = stored_sessions(factory)
    key = hashlib.sha256(first.encode()).hexdigest()
    assert key not in data["sessions"] and key in data["ended"]


async def test_logout_with_master_token_changes_nothing(factory):
    app, token = factory()
    set_login(factory)
    session = (await post_login(app)).json()["token"]
    async with client_for(app, token=token) as c:
        r = await c.post("/api/logout")
        assert r.status_code == 200 and r.json() == {"ok": True, "revoked": False}
        assert (await c.get("/api/tools")).status_code == 200
    assert (await get_tools(app, session)).status_code == 200


async def test_password_change_invalidates_sessions_without_restart(factory):
    app, _ = factory()
    set_login(factory)
    session = (await post_login(app)).json()["token"]
    assert (await get_tools(app, session)).status_code == 200
    set_login(factory, password="Neues-Passwort-2")
    r = await get_tools(app, session)
    assert r.status_code == 401 and "Sitzung abgelaufen" in r.json()["detail"]
    assert (await post_login(app)).status_code == 401
    r = await post_login(app, password="Neues-Passwort-2")
    assert r.status_code == 200
    assert (await get_tools(app, r.json()["token"])).status_code == 200


async def test_username_change_invalidates_sessions(factory):
    app, _ = factory()
    stored = set_login(factory)
    session = (await post_login(app)).json()["token"]
    login.write_login(secrets_file(factory), "Pepper", stored)  # gleicher Hash, anderer Name
    assert (await get_tools(app, session)).status_code == 401
    assert (await post_login(app, username="pepper")).json()["username"] == "Pepper"


async def test_removing_login_invalidates_sessions(factory):
    app, token = factory()
    set_login(factory)
    session = (await post_login(app)).json()["token"]
    assert login.remove_login(secrets_file(factory)) is True
    assert (await get_tools(app, session)).status_code == 401
    assert (await post_login(app)).status_code == 409
    assert (await get_tools(app, token)).status_code == 200  # API-Token bleibt


async def test_secrets_reread_only_when_file_changes(factory, monkeypatch):
    app, _ = factory()
    set_login(factory)
    session = (await post_login(app)).json()["token"]
    reads = []
    real = login.read_secrets
    monkeypatch.setattr(login, "read_secrets", lambda path: reads.append(path) or real(path))
    for _ in range(5):
        assert (await get_tools(app, session)).status_code == 200
    assert reads == []
    set_login(factory, password="Neues-Passwort-2")
    reads.clear()  # write_login liest selbst einmal
    assert (await get_tools(app, session)).status_code == 401
    assert (await get_tools(app, session)).status_code == 401
    assert len(reads) == 1


async def test_sliding_expiry(factory):
    app, token = factory()
    set_login(factory)
    now = use_clock(app)
    session = (await post_login(app)).json()["token"]
    now[0] += 89 * DAY
    assert (await get_tools(app, session)).status_code == 200
    now[0] += 89 * DAY  # 178 Tage nach der Anmeldung, aber nur 89 seit der letzten Nutzung
    assert (await get_tools(app, session)).status_code == 200
    now[0] += 90 * DAY
    r = await get_tools(app, session)
    assert r.status_code == 401 and "Sitzung abgelaufen" in r.json()["detail"]
    for _ in range(6):  # zählt nicht als Fehlversuch
        assert (await get_tools(app, session)).status_code == 401
    assert (await get_tools(app, token)).status_code == 200
    assert stored_sessions(factory)["sessions"] == {}


async def test_last_used_is_written_at_most_every_ten_minutes(factory):
    app, _ = factory()
    set_login(factory)
    now = use_clock(app)
    session = (await post_login(app)).json()["token"]
    key = hashlib.sha256(session.encode()).hexdigest()
    assert stored_sessions(factory)["sessions"][key]["last_used"] == int(T0)
    now[0] += 5 * 60
    assert (await get_tools(app, session)).status_code == 200
    assert stored_sessions(factory)["sessions"][key]["last_used"] == int(T0)
    now[0] += 6 * 60
    assert (await get_tools(app, session)).status_code == 200
    entry = stored_sessions(factory)["sessions"][key]
    assert entry["last_used"] == int(T0) + 11 * 60
    assert entry["expires"] == entry["last_used"] + 90 * DAY
    # Beim Beenden des Servers wird der letzte Stand geschrieben
    now[0] += 60
    assert (await get_tools(app, session)).status_code == 200
    app.state.sessions.flush()
    assert stored_sessions(factory)["sessions"][key]["last_used"] == int(T0) + 12 * 60


async def test_at_most_twenty_sessions_least_recently_used_goes(factory):
    app, _ = factory()
    set_login(factory)
    now = use_clock(app)
    tokens = []
    for _ in range(20):
        now[0] += 1
        tokens.append((await post_login(app)).json()["token"])
    now[0] += 1
    assert (await get_tools(app, tokens[0])).status_code == 200  # die älteste wird benutzt …
    now[0] += 1
    newest = (await post_login(app)).json()["token"]
    assert app.state.sessions.count() == 20
    assert len(stored_sessions(factory)["sessions"]) == 20
    r = await get_tools(app, tokens[1])  # … also fällt die am längsten unbenutzte weg
    assert r.status_code == 401 and "Sitzung abgelaufen" in r.json()["detail"]
    for t in [tokens[0], *tokens[2:], newest]:
        assert (await get_tools(app, t)).status_code == 200


async def test_sessions_survive_restart(factory):
    set_login(factory)
    app, _ = factory()
    session = (await post_login(app)).json()["token"]
    app2, _ = factory()  # gleicher state-Ordner, gleiche secrets.yaml
    assert (await get_tools(app2, session)).status_code == 200
    async with client_for(app2, token=session) as c:
        assert (await c.post("/api/logout")).json()["revoked"] is True
    app3, _ = factory()
    assert (await get_tools(app3, session)).status_code == 401


@pytest.mark.parametrize("content", [
    "{kaputt", "[]", '{"version": 1, "sessions": []}', '{"version": 99, "sessions": {}}', "\udcff",
])
async def test_corrupt_sessions_file_means_no_sessions(factory, caplog, content):
    path = sessions_file(factory)
    path.parent.mkdir(parents=True)
    path.write_text(content, encoding="utf-8", errors="surrogateescape")
    set_login(factory)
    with caplog.at_level(logging.WARNING, logger="jarvis"):
        app, _ = factory()
    assert any("sessions.json" in rec.getMessage() for rec in caplog.records)
    session = (await post_login(app)).json()["token"]
    assert (await get_tools(app, session)).status_code == 200
    assert len(stored_sessions(factory)["sessions"]) == 1


async def test_invalid_session_entries_are_skipped(factory, caplog):
    set_login(factory)
    app, _ = factory()
    session = (await post_login(app)).json()["token"]
    data = stored_sessions(factory)
    good_key = next(iter(data["sessions"]))
    entry = data["sessions"][good_key]
    data["sessions"].update({
        "nicht-hex": entry,
        "a" * 64: {**entry, "created": "gestern"},
        "b" * 64: {**entry, "expires": float("inf")},
        "c" * 64: {**entry, "fp": "zu-kurz"},
        "d" * 64: "kein Eintrag",
    })
    sessions_file(factory).write_text(json.dumps(data), encoding="utf-8")  # json schreibt inf als Infinity
    with caplog.at_level(logging.WARNING, logger="jarvis"):
        app2, _ = factory()
    assert any("übersprungen" in rec.getMessage() for rec in caplog.records)
    assert app2.state.sessions.count() == 1
    assert (await get_tools(app2, session)).status_code == 200


async def test_concurrent_logins_are_limited_without_starving_other_routes(factory, monkeypatch):
    app, token = factory()
    set_login(factory)
    release = threading.Event()
    real = login._scrypt
    calls = []

    def slow(*args, **kwargs):
        calls.append(threading.current_thread().name)
        release.wait(10)
        return real(*args, **kwargs)

    monkeypatch.setattr(login, "_scrypt", slow)
    gate = app.state.login_gate
    try:
        async with client_for(app) as c, client_for(app, token=token) as owner:
            t1 = asyncio.create_task(c.post("/api/login", json={"username": USER, "password": PASSWORD}))
            t2 = asyncio.create_task(c.post("/api/login", json={"username": USER, "password": "falsch-falsch"}))
            for _ in range(500):
                if gate["active"] == 2 and calls:
                    break
                await asyncio.sleep(0.01)
            assert gate["active"] == 2 and len(calls) == 1  # einer rechnet, einer wartet (ohne Thread)
            r3 = await c.post("/api/login", json={"username": USER, "password": PASSWORD})
            assert r3.status_code == 503 and r3.json() == {"ok": False, "error": "Gerade läuft schon eine "
                                                           "Anmeldung – bitte gleich noch einmal versuchen."}
            # Der allgemeine Thread-Pool bleibt frei, andere Routen antworten sofort.
            assert anyio.to_thread.current_default_thread_limiter().borrowed_tokens == 0
            assert (await owner.get("/api/tools")).status_code == 200
            assert (await owner.get("/api/status")).status_code == 200
            release.set()
            r1, r2 = await t1, await t2
    finally:
        release.set()
    assert {r1.status_code, r2.status_code} == {200, 401}
    assert gate["active"] == 0 and len(calls) == 2


async def test_queued_login_does_not_hash_once_ip_is_locked(factory, monkeypatch):
    app, _ = factory()
    set_login(factory)
    release = threading.Event()
    real = login._scrypt
    calls = []

    def slow(*args, **kwargs):
        calls.append(1)
        release.wait(10)
        return real(*args, **kwargs)

    monkeypatch.setattr(login, "_scrypt", slow)
    gate = app.state.login_gate
    try:
        async with client_for(app) as c:
            t1 = asyncio.create_task(c.post("/api/login", json={"username": USER, "password": "falsch-1234"}))
            t2 = asyncio.create_task(c.post("/api/login", json={"username": USER, "password": PASSWORD}))
            for _ in range(500):
                if gate["active"] == 2 and calls:
                    break
                await asyncio.sleep(0.01)
            for _ in range(5):  # z. B. falsche Tokens derselben IP in der Zwischenzeit
                app.state.auth.lockout.fail(LAN_IP)
            release.set()
            r1, r2 = await t1, await t2
    finally:
        release.set()
    assert r1.status_code == 401  # rechnete schon
    assert r2.status_code == 429 and "Retry-After" in r2.headers  # wartete → rechnet gar nicht mehr
    assert len(calls) == 1


async def test_queued_wrong_login_sees_the_lock_from_the_one_before(factory, monkeypatch):
    """Der Fehlversuch zählt schon im Worker: die wartende Anmeldung derselben IP rechnet danach nicht mehr."""
    app, _ = factory()
    set_login(factory)
    release = threading.Event()
    real = login._scrypt
    calls = []

    def slow(*args, **kwargs):
        calls.append(1)
        release.wait(10)
        return real(*args, **kwargs)

    for _ in range(4):  # vier Fehlversuche schon vorher – der fünfte sperrt
        app.state.auth.lockout.fail(LAN_IP)
    monkeypatch.setattr(login, "_scrypt", slow)
    gate = app.state.login_gate
    try:
        async with client_for(app) as c:
            t1 = asyncio.create_task(c.post("/api/login", json={"username": USER, "password": "falsch-1234"}))
            t2 = asyncio.create_task(c.post("/api/login", json={"username": USER, "password": "falsch-5678"}))
            for _ in range(500):
                if gate["active"] == 2 and calls:
                    break
                await asyncio.sleep(0.01)
            release.set()
            r1, r2 = await t1, await t2
    finally:
        release.set()
    assert r1.status_code == 401
    assert r2.status_code == 429 and "Retry-After" in r2.headers
    assert len(calls) == 1


async def test_master_token_works_with_login_configured(factory):
    app, token = factory()
    set_login(factory)
    assert (await get_tools(app, token)).status_code == 200
    assert (await get_tools(app, "y" * 43)).status_code == 401
    async with client_for(app, token=token) as c:
        assert (await c.get("/api/status")).json()["auth"]["kind"] == "token"


def test_sessions_file_env_independent(tmp_path):
    """SessionStore braucht keinen Server: create/check/revoke direkt (z. B. für spätere Werkzeuge)."""
    path = tmp_path / "secrets.yaml"
    login.write_login(path, USER, login.hash_password(PASSWORD))
    store = login.SessionStore(tmp_path / "state" / "sessions.json", path, clock=lambda: T0)
    fp = login.login_fingerprint(login.read_login(path))
    token = store.create(fp, "Test")
    assert store.check(token) == ("valid", USER)
    assert store.check("x" * 43) == ("unknown", None)
    assert store.check("x" * 600) == ("unknown", None)
    assert store.revoke(token) is True and store.revoke(token) is False
    assert store.check(token) == ("ended", None)
    assert os.path.exists(tmp_path / "state" / "sessions.json")


async def test_password_changed_while_hashing_gives_no_session(factory, monkeypatch):
    app, _ = factory()
    set_login(factory, password="Neues-Passwort-2")
    newer = (await post_login(app, password="Neues-Passwort-2")).json()["token"]
    real = login.check_credentials

    def change_during_hash(*args):
        ok = real(*args)
        login.write_login(secrets_file(factory), USER, login.hash_password("Drittes-Passwort-3"))
        return ok

    monkeypatch.setattr(login, "check_credentials", change_during_hash)
    r = await post_login(app, password="Drittes-Passwort-3")  # rechnete noch gegen den alten Hash
    assert r.status_code == 401
    monkeypatch.setattr(login, "check_credentials", real)
    third = (await post_login(app, password="Drittes-Passwort-3")).json()["token"]
    assert (await get_tools(app, third)).status_code == 200
    assert (await get_tools(app, newer)).status_code == 401


def test_stale_fingerprint_does_not_end_current_sessions(tmp_path):
    path = tmp_path / "secrets.yaml"
    login.write_login(path, USER, login.hash_password(PASSWORD))
    store = login.SessionStore(tmp_path / "sessions.json", path, clock=lambda: T0)
    old_fp = login.login_fingerprint(login.read_login(path))
    login.write_login(path, USER, login.hash_password("Neues-Passwort-2"))
    new_fp = login.login_fingerprint(login.read_login(path))
    current = store.create(new_fp, "neu")
    store.create(old_fp, "veraltet")
    assert store.check(current) == ("valid", USER)
