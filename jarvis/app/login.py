"""Lokale Anmeldung mit Benutzername + Passwort und Sitzungen (statt den 43-Zeichen-Token abzutippen).

- Kein Online-Konto, keine Cloud: Name und Passwort-Hash stehen in secrets.yaml
  (`login: {username: ..., password_hash: ...}`) neben `api_token`. Der API-Token funktioniert immer weiter
  (Rückfallebene, Skripte).
- Passwort-Hash: scrypt mit N=2^17, r=8, p=1 (OWASP Password Storage Cheat Sheet), 16 Byte Salt, 32 Byte
  Ergebnis, selbstbeschreibend `scrypt$<n>$<r>$<p>$<salt>$<hash>` (Base64url ohne "="), damit sich die
  Parameter später ändern lassen. Speicherbedarf 128*r*n Byte = 128 MiB, ca. 0,5 s pro Hash.
  Das Passwort wird vor dem Hashen per Unicode-NFKC normalisiert (NIST SP 800-63B), damit „ä“ vom Handy
  (ein Zeichen) und „a + Trema“ (zwei Zeichen) dasselbe Passwort sind.
- Sitzungen: state/sessions.json speichert nur sha256(Sitzungs-Token) als Hex, nie den Token. Gültig 90 Tage
  ab der letzten Nutzung, höchstens 20 (die am längsten unbenutzte fällt weg). Jede Sitzung trägt einen
  Fingerabdruck `fp` des Logins: Ändert sich Name oder Passwort oder wird der Login entfernt, sind alle
  Sitzungen sofort ungültig – auch ohne Neustart, denn secrets.yaml wird neu gelesen, sobald sich
  Größe/Änderungszeit ändern.
- Beendete Sitzungen (abgemeldet, abgelaufen, verdrängt, Passwort geändert) merkt sich die Datei noch eine
  Weile unter "ended" (auch nur als sha256): Schickt das Handy so einen alten Token, gibt es 401 „Sitzung
  abgelaufen“, ohne dass das als Rateversuch zählt (siehe app/auth.py TokenAuth).
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import json
import logging
import math
import os
import re
import secrets
import threading
import time
import unicodedata
from collections import deque
from pathlib import Path
from typing import Any, Callable

from app.auth import SecretsUnreadable, atomic_write_text, read_secrets, write_secrets

log = logging.getLogger("jarvis")

# --- Passwort-Hash ------------------------------------------------------------------------------
# Produktionswerte. Tests setzen SCRYPT_N per monkeypatch klein (nur für neu erzeugte Hashes; geprüft wird
# immer mit den Parametern, die im gespeicherten Hash stehen).
SCRYPT_N = 2**17
SCRYPT_R = 8
SCRYPT_P = 1
SCRYPT_MAXMEM = 256 * 1024 * 1024  # Python-Doku hashlib.scrypt: OpenSSL erlaubt sonst nur 32 MiB
SALT_BYTES = 16
HASH_BYTES = 32
# Obergrenzen beim Prüfen gespeicherter Hashes (alles darüber wird ohne Rechnen abgelehnt)
MAX_N = 2**20
MAX_R = 16
MAX_P = 4
_MAX_HASH_TEXT = 300

USERNAME_MAX = 32
PASSWORD_MIN = 8
PASSWORD_MAX = 256

# --- Sitzungen ----------------------------------------------------------------------------------
SESSIONS_FILE = "sessions.json"
SESSION_DAYS = 90
SESSION_TTL = SESSION_DAYS * 24 * 3600
MAX_SESSIONS = 20
TOUCH_INTERVAL = 10 * 60  # last_used höchstens alle 10 min pro Sitzung auf die Platte schreiben
ENDED_KEEP = 200
ENDED_TTL = 2 * SESSION_TTL
LABEL_MAX = 60
_MAX_TOKEN_TEXT = 512

# --- Globale Bremse für falsche Anmeldungen (über alle IPs) --------------------------------------
GLOBAL_MAX_FAILURES = 20
GLOBAL_WINDOW = 15 * 60

_USERNAME_RE = re.compile(r"[A-Za-z0-9._-]+")
_B64_RE = re.compile(r"[A-Za-z0-9_-]+")
_HASH_RE = re.compile(
    r"scrypt\$([1-9][0-9]{0,7})\$([1-9][0-9]{0,2})\$([1-9][0-9]?)\$([A-Za-z0-9_-]+)\$([A-Za-z0-9_-]+)"
)
_HEX64_RE = re.compile(r"[0-9a-f]{64}")
_HEX16_RE = re.compile(r"[0-9a-f]{16}")


def _b64e(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).decode("ascii").rstrip("=")


def _b64d(text: str) -> bytes | None:
    """Base64url ohne "=" – nur die kanonische Schreibweise (sonst None)."""
    if not _B64_RE.fullmatch(text) or len(text) % 4 == 1:
        return None
    try:
        data = base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))
    except ValueError:  # binascii.Error
        return None
    return data if _b64e(data) == text else None


def _password_bytes(password: str) -> bytes:
    # surrogatepass: Ein JSON-String darf einzelne Surrogate ("\ud800") enthalten – nie ein 500er.
    return unicodedata.normalize("NFKC", password).encode("utf-8", "surrogatepass")


def _scrypt(password: bytes, salt: bytes, n: int, r: int, p: int, dklen: int) -> bytes:
    """Die einzige Stelle, die rechnet (Tests zählen hier mit)."""
    # OpenSSL verlangt maxmem >= 128*r*(n+2) + 128*r*p (V- und B-Puffer); ausprobiert mit OpenSSL 3.0.
    maxmem = max(SCRYPT_MAXMEM, 128 * r * (n + 2 + p) + 64 * 1024)
    return hashlib.scrypt(password, salt=salt, n=n, r=r, p=p, maxmem=maxmem, dklen=dklen)


def hash_password(password: str) -> str:
    """scrypt-Hash im Format scrypt$n$r$p$salt$hash. Prüft die Regeln nicht – vorher validate_password()."""
    if not isinstance(password, str):
        raise TypeError("Das Passwort muss ein Text sein.")
    n, r, p = SCRYPT_N, SCRYPT_R, SCRYPT_P
    salt = secrets.token_bytes(SALT_BYTES)
    digest = _scrypt(_password_bytes(password), salt, n, r, p, HASH_BYTES)
    return f"scrypt${n}${r}${p}${_b64e(salt)}${_b64e(digest)}"


def parse_hash(stored: Any) -> tuple[int, int, int, bytes, bytes] | None:
    """(n, r, p, salt, hash) eines gültigen gespeicherten Hashes, sonst None (ohne etwas zu rechnen)."""
    if not isinstance(stored, str) or len(stored) > _MAX_HASH_TEXT:
        return None
    m = _HASH_RE.fullmatch(stored)
    if m is None:
        return None
    n, r, p = int(m[1]), int(m[2]), int(m[3])
    if n < 2 or n > MAX_N or n & (n - 1) or not 1 <= r <= MAX_R or not 1 <= p <= MAX_P:
        return None
    salt, digest = _b64d(m[4]), _b64d(m[5])
    if salt is None or digest is None or not 8 <= len(salt) <= 64 or not 16 <= len(digest) <= 64:
        return None
    return n, r, p, salt, digest


def verify_password(password: str, stored: str) -> bool:
    """True, wenn `password` zum gespeicherten Hash passt. Kaputte/zu große Hashes → False ohne Rechnen."""
    parsed = parse_hash(stored)
    if parsed is None or not isinstance(password, str):
        return False
    n, r, p, salt, expected = parsed
    try:
        actual = _scrypt(_password_bytes(password), salt, n, r, p, len(expected))
    except (ValueError, MemoryError) as exc:  # z. B. zu wenig Speicher für die gespeicherten Parameter
        log.warning("Passwort-Hash konnte nicht berechnet werden: %s", exc)
        return False
    return hmac.compare_digest(actual, expected)


def validate_username(name: str) -> str:
    """Bereinigter Name (ohne Leerzeichen am Rand) oder ValueError mit deutscher Meldung."""
    if not isinstance(name, str):
        raise ValueError("Der Benutzername muss ein Text sein.")
    cleaned = name.strip()
    if not cleaned:
        raise ValueError("Der Benutzername darf nicht leer sein.")
    if len(cleaned) > USERNAME_MAX:
        raise ValueError(f"Der Benutzername darf höchstens {USERNAME_MAX} Zeichen lang sein.")
    if not _USERNAME_RE.fullmatch(cleaned):
        raise ValueError(
            "Der Benutzername darf nur A-Z, a-z, 0-9 sowie Punkt, Unterstrich und Bindestrich enthalten "
            "(keine Leerzeichen, keine Umlaute)."
        )
    return cleaned


def validate_password(password: str) -> None:
    """ValueError mit deutscher Meldung, wenn das Passwort gegen die Regeln verstößt (8–256 Zeichen)."""
    if not isinstance(password, str):
        raise ValueError("Das Passwort muss ein Text sein.")
    if len(password) < PASSWORD_MIN:
        raise ValueError(f"Das Passwort muss mindestens {PASSWORD_MIN} Zeichen lang sein.")
    if len(password) > PASSWORD_MAX:
        raise ValueError(f"Das Passwort darf höchstens {PASSWORD_MAX} Zeichen lang sein.")


# --- Login in secrets.yaml ----------------------------------------------------------------------
def _login_from_data(data: Any) -> tuple[dict[str, str] | None, str | None]:
    """(Login, Problem): Login None ohne Problem = keiner eingerichtet; mit Problem = Eintrag ungültig."""
    if not isinstance(data, dict) or data.get("login") is None:
        return None, None
    entry = data["login"]
    if not isinstance(entry, dict):
        return None, "„login“ ist kein Eintrag mit username und password_hash"
    name, stored = entry.get("username"), entry.get("password_hash")
    try:
        if validate_username(name) != name:
            return None, "„login.username“ hat Leerzeichen am Rand"
    except ValueError as exc:
        return None, f"„login.username“: {exc}"
    if parse_hash(stored) is None:
        return None, "„login.password_hash“ ist kein gültiger scrypt-Hash"
    return {"username": name, "password_hash": stored}, None


def read_login(secrets_path: Path) -> dict[str, str] | None:
    """{"username", "password_hash"} aus secrets.yaml; None, wenn keiner da, ungültig oder unlesbar."""
    try:
        data = read_secrets(secrets_path)
    except (OSError, ValueError):
        return None
    return _login_from_data(data)[0]


def write_login(secrets_path: Path, username: str, password_hash: str) -> None:
    """Setzt `login` in secrets.yaml; api_token, alle anderen Schlüssel und die Kopfzeile bleiben.

    ValueError bei ungültigem Namen/Hash; OSError (SecretsUnreadable) wenn secrets.yaml existiert, aber
    nicht lesbar ist – die Datei bleibt dann unverändert.
    """
    name = validate_username(username)
    if parse_hash(password_hash) is None:
        raise ValueError("Ungültiger Passwort-Hash (erwartet scrypt$n$r$p$salt$hash).")
    data = read_secrets(secrets_path)
    data = {} if data is None else data
    data["login"] = {"username": name, "password_hash": password_hash}
    write_secrets(secrets_path, data)


def remove_login(secrets_path: Path) -> bool:
    """Entfernt `login` aus secrets.yaml. True, wenn etwas entfernt wurde. OSError wie bei write_login."""
    data = read_secrets(secrets_path)
    if not data or "login" not in data:
        return False
    del data["login"]
    write_secrets(secrets_path, data)
    return True


def login_fingerprint(login: dict[str, str]) -> str:
    """Erste 16 Hex-Zeichen von sha256(name.casefold() + "\\0" + password_hash)."""
    raw = (login["username"].casefold() + "\0" + login["password_hash"]).encode("utf-8")
    return hashlib.sha256(raw).hexdigest()[:16]


def check_credentials(login: dict[str, str], username: str, password: str) -> bool:
    """Genau eine Hash-Berechnung – auch bei unbekanntem Namen (die Antwortzeit verrät keine gültigen Namen)."""
    # Über sha256 verglichen: gleich lange Werte, damit auch die Länge des Namens nicht an der Laufzeit hängt.
    typed = hashlib.sha256(username.strip().casefold().encode("utf-8", "surrogatepass")).digest()
    name_ok = hmac.compare_digest(typed, hashlib.sha256(login["username"].casefold().encode("utf-8")).digest())
    password_ok = verify_password(password, login["password_hash"])
    return name_ok and password_ok


# --- Hilfen für die Login-Route -------------------------------------------------------------------
_OS_NAMES = (
    ("Android", "Android"), ("iPhone", "iPhone"), ("iPad", "iPad"), ("CrOS", "ChromeOS"),
    ("Windows", "Windows"), ("Macintosh", "Mac"), ("Mac OS X", "Mac"), ("Linux", "Linux"),
)
_BROWSER_NAMES = (
    ("Edg", "Edge"), ("OPR/", "Opera"), ("SamsungBrowser", "Samsung Internet"), ("FxiOS", "Firefox"),
    ("Firefox/", "Firefox"), ("CriOS", "Chrome"), ("Chrome/", "Chrome"), ("Safari/", "Safari"),
)
_UA_WORD_RE = re.compile(r"[A-Za-z][A-Za-z_-]{0,29}")


def summarize_user_agent(user_agent: str) -> str:
    """Kurze Gerätebeschreibung für eine Sitzung („Chrome auf Android“), höchstens 60 Zeichen, nie eine IP."""
    ua = user_agent or ""
    browser = next((name for key, name in _BROWSER_NAMES if key in ua), None)
    system = next((name for key, name in _OS_NAMES if key in ua), None)
    if browser and system:
        label = f"{browser} auf {system}"
    elif browser or system:
        label = browser or f"Browser auf {system}"
    else:
        # Programme wie curl/PowerShell: nur das erste Wort aus Buchstaben (keine Ziffern/Punkte → keine IP)
        word = _UA_WORD_RE.match(ua.strip())
        label = word.group(0) if word else "Unbekanntes Gerät"
    return label[:LABEL_MAX]


class LoginBudget:
    """Globale Bremse: mehr als GLOBAL_MAX_FAILURES falsche Anmeldungen in GLOBAL_WINDOW s (über alle IPs)
    sperren POST /api/login, bis genug alte Fehlversuche aus dem Zeitfenster gefallen sind. Token und
    bestehende Sitzungen sind davon nicht betroffen."""

    def __init__(
        self,
        max_failures: int = GLOBAL_MAX_FAILURES,
        window: float = GLOBAL_WINDOW,
        clock: Callable[[], float] = time.monotonic,
    ) -> None:
        self.max_failures = max_failures
        self.window = window
        self.clock = clock
        self._times: deque[float] = deque()
        self._lock = threading.Lock()

    def _prune(self, now: float) -> None:
        while self._times and self._times[0] <= now - self.window:
            self._times.popleft()

    def remaining(self) -> float:
        with self._lock:
            now = self.clock()
            self._prune(now)
            if len(self._times) <= self.max_failures:
                return 0.0
            return self._times[len(self._times) - self.max_failures - 1] + self.window - now

    def fail(self) -> None:
        with self._lock:
            now = self.clock()
            self._prune(now)
            self._times.append(now)


# --- Sitzungen ------------------------------------------------------------------------------------
def session_key(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8", "surrogatepass")).hexdigest()


def _number(value: Any) -> int | None:
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        return None  # json.loads akzeptiert auch NaN/Infinity
    return int(value)


class SessionStore:
    """Sitzungen in state/sessions.json (nur sha256 der Tokens), threadsicher, atomar geschrieben.

    `clock` (Unix-Sekunden) ist austauschbar, damit Tests die 90 Tage nicht abwarten müssen.
    """

    def __init__(
        self,
        path: Path,
        secrets_path: Path,
        *,
        clock: Callable[[], float] = time.time,
        ttl: float = SESSION_TTL,
        max_sessions: int = MAX_SESSIONS,
        touch_interval: float = TOUCH_INTERVAL,
    ) -> None:
        self.path = path
        self.secrets_path = secrets_path
        self.clock = clock
        self.ttl = int(ttl)
        self.max_sessions = max_sessions
        self.touch_interval = touch_interval
        self._lock = threading.Lock()
        self._login_lock = threading.Lock()
        self._login_sig: tuple | None = None
        self._login_loaded = False
        self._unreadable_sig: tuple | None = None
        self._login: dict[str, str] | None = None
        self._login_fp: str | None = None
        self._sessions: dict[str, dict[str, Any]] = {}
        self._ended: dict[str, int] = {}
        self._saved_last_used: dict[str, int] = {}
        self._load()

    # --- Login aus secrets.yaml (bei Änderung neu lesen) -----------------------------------------
    def current(self) -> tuple[dict[str, str] | None, str | None]:
        """(Login, Fingerabdruck) – liest secrets.yaml neu, wenn sich Datei/Größe/Zeitstempel geändert haben."""
        try:
            st = os.stat(self.secrets_path)
            sig: tuple | None = (st.st_ino, st.st_dev, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
        except OSError:
            sig = None
        with self._login_lock:
            if self._login_loaded and sig == self._login_sig:
                return (dict(self._login) if self._login else None), self._login_fp
            if sig is None:
                login, problem = None, None
            else:
                try:
                    login, problem = _login_from_data(read_secrets(self.secrets_path))
                except SecretsUnreadable as exc:
                    login, problem = None, str(exc)
                except OSError as exc:
                    # Vorübergehend gesperrt (z. B. Virenscanner): alten Stand behalten, später neu lesen.
                    if self._unreadable_sig != sig:
                        self._unreadable_sig = sig
                        log.warning("%s nicht lesbar (%s) – Login-Stand bleibt.", self.secrets_path.name, exc)
                    return (dict(self._login) if self._login else None), self._login_fp
            if problem:
                log.warning("Anmeldung mit Name/Passwort ist aus: %s (%s).", problem, self.secrets_path.name)
            self._login_sig, self._login_loaded = sig, True
            self._login = login
            self._login_fp = login_fingerprint(login) if login else None
            return (dict(login) if login else None), self._login_fp

    def current_login(self) -> dict[str, str] | None:
        return self.current()[0]

    # --- Sitzungen -----------------------------------------------------------------------------
    def create(self, fp: str, label: str = "") -> str:
        """Neue Sitzung für den Login mit Fingerabdruck `fp`; gibt den Token zurück (nur dieses eine Mal)."""
        token = secrets.token_urlsafe(32)
        key = session_key(token)
        now = int(self.clock())
        current_fp = self.current()[1]
        with self._lock:
            # Sitzungen eines anderen Logins nur beenden, wenn `fp` wirklich der aktuelle ist (hat sich
            # secrets.yaml gerade geändert, darf eine veraltete Anmeldung die neuen Sitzungen nicht beenden).
            self._prune(now, fp if fp == current_fp else None)
            self._sessions[key] = {
                "created": now,
                "last_used": now,
                "expires": now + self.ttl,
                "fp": fp,
                "label": str(label)[:LABEL_MAX],
            }
            self._evict(now)
            self._save()
        return token

    def check(self, token: str) -> tuple[str, str | None]:
        """("valid", Benutzername) | ("ended", None) | ("unknown", None). Verlängert gültige Sitzungen."""
        if not isinstance(token, str) or not token or len(token) > _MAX_TOKEN_TEXT:
            return "unknown", None
        key = session_key(token)
        login, fp = self.current()
        now = int(self.clock())
        with self._lock:
            entry = self._sessions.get(key)
            if entry is None:
                return ("ended" if key in self._ended else "unknown"), None
            if now >= entry["expires"]:
                self._end(key, now)
                self._save()
                return "ended", None
            if login is None or entry["fp"] != fp:
                # Ohne gültigen Login bleibt die Sitzung liegen (stellt jemand secrets.yaml wieder her, gilt sie
                # wieder); bei einem anderen gültigen Login ist sie endgültig vorbei.
                if login is not None:
                    self._end(key, now)
                    self._save()
                return "ended", None
            entry["last_used"] = now
            entry["expires"] = now + self.ttl
            self._sessions[key] = self._sessions.pop(key)  # ans Ende: Reihenfolge = zuletzt benutzt
            if now - self._saved_last_used.get(key, 0) >= self.touch_interval:
                self._save()
            return "valid", login["username"]

    def revoke(self, token: str) -> bool:
        """Beendet die Sitzung zu `token`. True, wenn es sie gab."""
        if not isinstance(token, str) or not token or len(token) > _MAX_TOKEN_TEXT:
            return False
        key = session_key(token)
        with self._lock:
            if key not in self._sessions:
                return False
            self._end(key, int(self.clock()))
            self._save()
            return True

    def flush(self) -> None:
        """Noch nicht gespeicherte last_used-Werte schreiben (beim Beenden des Servers)."""
        with self._lock:
            if any(s["last_used"] != self._saved_last_used.get(k) for k, s in self._sessions.items()):
                self._save()

    def count(self) -> int:
        with self._lock:
            return len(self._sessions)

    # --- intern (Aufrufer hält self._lock) -------------------------------------------------------
    def _end(self, key: str, now: int) -> None:
        self._sessions.pop(key, None)
        self._saved_last_used.pop(key, None)
        self._ended[key] = now
        if len(self._ended) > ENDED_KEEP:
            for old in sorted(self._ended, key=self._ended.__getitem__)[: len(self._ended) - ENDED_KEEP]:
                del self._ended[old]

    def _prune(self, now: int, fp: str | None) -> None:
        """Abgelaufene Sitzungen (und mit `fp`: die eines anderen Logins) beenden, alte Einträge vergessen."""
        for key in [k for k, s in self._sessions.items() if now >= s["expires"] or (fp and s["fp"] != fp)]:
            self._end(key, now)
        for key in [k for k, t in self._ended.items() if now - t >= ENDED_TTL]:
            del self._ended[key]

    def _evict(self, now: int) -> None:
        while len(self._sessions) > self.max_sessions:
            oldest = min(self._sessions, key=lambda k: self._sessions[k]["last_used"])
            self._end(oldest, now)

    def _save(self) -> None:
        payload = {"version": 1, "sessions": self._sessions, "ended": self._ended}
        try:
            atomic_write_text(self.path, json.dumps(payload, indent=1) + "\n")
        except OSError as exc:
            log.warning("%s konnte nicht gespeichert werden: %s", self.path.name, exc)
            return
        self._saved_last_used = {k: s["last_used"] for k, s in self._sessions.items()}

    def _load(self) -> None:
        try:
            text = self.path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return
        except (OSError, UnicodeDecodeError) as exc:
            log.warning("%s nicht lesbar (%s) – keine gespeicherten Sitzungen.", self.path.name, exc)
            return
        try:
            data = json.loads(text)
        except (ValueError, RecursionError):
            data = None
        if not isinstance(data, dict) or data.get("version") != 1 or not isinstance(data.get("sessions"), dict):
            log.warning("%s ist beschädigt – keine Sitzungen (alle Geräte neu anmelden).", self.path.name)
            return
        skipped = 0
        loaded: list[tuple[str, dict[str, Any]]] = []
        for key, entry in data["sessions"].items():
            parsed = self._parse_entry(key, entry)
            if parsed is None:
                skipped += 1
            else:
                loaded.append((key, parsed))
        ended = data.get("ended") if isinstance(data.get("ended"), dict) else {}
        for key, when in ended.items():
            when = _number(when)
            if isinstance(key, str) and _HEX64_RE.fullmatch(key) and when is not None:
                self._ended[key] = when
        if skipped:
            log.warning("%s: %d ungültige Sitzungseinträge übersprungen.", self.path.name, skipped)
        loaded.sort(key=lambda item: item[1]["last_used"])
        self._sessions = dict(loaded)
        self._saved_last_used = {k: s["last_used"] for k, s in self._sessions.items()}
        now = int(self.clock())
        with self._lock:
            before = len(self._sessions)
            self._prune(now, None)
            self._evict(now)
            if len(self._sessions) != before or skipped:
                self._save()

    @staticmethod
    def _parse_entry(key: Any, entry: Any) -> dict[str, Any] | None:
        if not isinstance(key, str) or not _HEX64_RE.fullmatch(key) or not isinstance(entry, dict):
            return None
        values = {name: _number(entry.get(name)) for name in ("created", "last_used", "expires")}
        fp, label = entry.get("fp"), entry.get("label", "")
        if None in values.values() or not isinstance(fp, str) or not _HEX16_RE.fullmatch(fp):
            return None
        if not isinstance(label, str):
            label = ""
        return {**values, "fp": fp, "label": label[:LABEL_MAX]}
