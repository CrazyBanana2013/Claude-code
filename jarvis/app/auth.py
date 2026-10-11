"""Token-Authentifizierung mit Sperre nach Fehlversuchen; Lesen/Schreiben von secrets.yaml.

Neben dem API-Token (`api_token`) kann secrets.yaml einen lokalen Login enthalten
(`login: {username, password_hash}`, siehe app/login.py). Wer secrets.yaml schreibt, behält alle
anderen Schlüssel und die Kopfzeile und schreibt atomar (`write_secrets`).
"""

from __future__ import annotations

import hmac
import os
import secrets
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any, Callable, Protocol

import yaml
from fastapi import HTTPException, Request

MAX_FAILURES = 5
LOCKOUT_SECONDS = 60
SECRETS_HEADER = "# Von JARVIS erzeugt. Nicht committen, nicht teilen.\n"
SESSION_ENDED = "Sitzung abgelaufen. Bitte erneut anmelden."


class SecretsUnreadable(OSError):
    """secrets.yaml existiert, ist aber kein lesbares YAML-Mapping – die Datei bleibt unverändert.

    Unterklasse von OSError: Für Aufrufer ist das ein Dateiproblem (wie eine fehlende Leseberechtigung),
    kein Eingabefehler (der wäre ValueError).
    """


def atomic_write_text(path: Path, text: str) -> None:
    """Schreibt in eine temporäre Datei im selben Ordner (0600) und ersetzt dann in einem Schritt."""
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        try:
            os.chmod(tmp, 0o600)
        except OSError:
            pass
        _replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def _replace(src: str, dst: Path, attempts: int = 10) -> None:
    # Unter Windows schlägt os.replace fehl, solange ein anderes Programm (Virenscanner, ein lesender
    # Server-Thread) die Zieldatei ohne FILE_SHARE_DELETE offen hat – kurz warten und erneut versuchen.
    for attempt in range(attempts):
        try:
            os.replace(src, dst)
            return
        except PermissionError:
            if sys.platform != "win32" or attempt == attempts - 1:
                raise
            time.sleep(0.05)


def read_secrets(path: Path) -> dict[str, Any] | None:
    """Inhalt von secrets.yaml als dict; None, wenn die Datei fehlt.

    Andere Lesefehler (Rechte, Ordner statt Datei) kommen als OSError, kaputtes YAML/kein Mapping als
    SecretsUnreadable.
    """
    try:
        text = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return None
    except UnicodeDecodeError:
        raise SecretsUnreadable(f"{path.name} ist keine UTF-8-Textdatei und bleibt unverändert.") from None
    try:
        data = yaml.safe_load(text)
    except yaml.YAMLError:
        raise SecretsUnreadable(f"{path.name} ist kein gültiges YAML und bleibt unverändert.") from None
    if data is None:
        return {}
    if not isinstance(data, dict):
        raise SecretsUnreadable(f"{path.name} enthält keine Schlüssel/Wert-Einträge und bleibt unverändert.")
    return data


def write_secrets(path: Path, data: dict[str, Any]) -> None:
    """Schreibt secrets.yaml atomar mit der JARVIS-Kopfzeile (Reihenfolge der Schlüssel bleibt)."""
    text = SECRETS_HEADER + yaml.safe_dump(data, sort_keys=False, allow_unicode=True, default_flow_style=False)
    atomic_write_text(path, text)


def load_or_create_token(path: Path, announce: Callable[[str], None] = print) -> str:
    """Liest den API-Token aus secrets.yaml oder erzeugt beim ersten Start einen neuen.

    Andere Einträge (z. B. `login`) bleiben beim Erzeugen erhalten.
    """
    data: Any = {}
    if path.exists():
        try:
            data = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
        except (UnicodeDecodeError, yaml.YAMLError):
            raise SecretsUnreadable(
                f"{path} ist kein gültiges YAML. Datei reparieren oder löschen (dann gibt es einen neuen "
                "API-Token und der Login muss neu eingerichtet werden)."
            ) from None
        token = data.get("api_token") if isinstance(data, dict) else None
        if isinstance(token, str) and len(token) >= 32:
            return token
    token = secrets.token_urlsafe(32)
    others = {k: v for k, v in data.items() if k != "api_token"} if isinstance(data, dict) else {}
    write_secrets(path, {"api_token": token, **others})
    announce(
        "\n=== JARVIS: Neuer API-Token erzeugt (wird nur jetzt angezeigt) ===\n"
        f"{token}\n"
        f"Gespeichert in: {path}\n"
        "Beim ersten Öffnen der Oberfläche eingeben.\n"
    )
    return token


class Lockout:
    """Zählt Fehlversuche pro IP; nach MAX_FAILURES ist die IP LOCKOUT_SECONDS gesperrt."""

    def __init__(
        self,
        max_failures: int = MAX_FAILURES,
        lock_seconds: float = LOCKOUT_SECONDS,
        clock: Callable[[], float] = time.monotonic,
    ) -> None:
        self.max_failures = max_failures
        self.lock_seconds = lock_seconds
        self.clock = clock
        self._failures: dict[str, int] = {}
        self._locked_until: dict[str, float] = {}
        self._lock = threading.Lock()

    def remaining(self, ip: str) -> float:
        with self._lock:
            until = self._locked_until.get(ip)
            if until is None:
                return 0.0
            left = until - self.clock()
            if left <= 0:
                del self._locked_until[ip]
                self._failures.pop(ip, None)
                return 0.0
            return left

    def fail(self, ip: str) -> None:
        with self._lock:
            count = self._failures.get(ip, 0) + 1
            self._failures[ip] = count
            if count >= self.max_failures:
                self._locked_until[ip] = self.clock() + self.lock_seconds

    def success(self, ip: str) -> None:
        with self._lock:
            self._failures.pop(ip, None)


class SessionChecker(Protocol):
    """Was TokenAuth von der Sitzungsverwaltung braucht (app/login.py: SessionStore)."""

    def check(self, token: str) -> tuple[str, str | None]:
        """("valid", Benutzername) | ("ended", None) für eine beendete Sitzung | ("unknown", None)."""
        ...


class TokenAuth:
    """FastAPI-Dependency: verlangt `Authorization: Bearer <token>`.

    Gültig ist der API-Token aus secrets.yaml (Vergleich mit hmac.compare_digest) oder ein Sitzungs-Token aus
    POST /api/login (Nachschlagen über sha256, siehe app/login.py). Danach steht in `request.state.auth`
    {"kind": "token"|"session", "username": str|None}.

    - Nach MAX_FAILURES falschen Tokens ist die Absender-IP LOCKOUT_SECONDS gesperrt: Jede Anfrage MIT Token
      bekommt dann 429, ohne dass der Token überhaupt verglichen wird (sonst könnte man während der Sperre
      weiter raten). Die Sperre verlängert sich durch weitere Versuche nicht. Falsche Anmeldungen über
      POST /api/login zählen in dieselbe Sperre.
    - Anfragen ganz ohne Authorization-Header bekommen immer 401 und zählen nicht als Fehlversuch: Die schickt
      z. B. eine fremde Webseite per <img src="http://127.0.0.1:8765/api/…"> – damit soll niemand den User
      aussperren können. Raten kann man ohne Token ohnehin nicht.
    - Ein Sitzungs-Token, den JARVIS selbst ausgegeben hat, der aber abgelaufen, abgemeldet oder durch eine
      Passwortänderung ungültig ist, bekommt 401 („Sitzung abgelaufen“) und zählt ebenfalls nicht: Das ist
      kein Rateversuch (so einen Token kennt nur, wer ihn einmal gültig hatte), sondern z. B. das Handy, das
      nach einer Passwortänderung mit dem alten Token mehrere Anfragen gleichzeitig schickt.
    - async: Die Prüfung braucht keinen Thread aus dem Pool (den sonst z. B. viele gleichzeitige
      Spracherkennungen belegen könnten). Mit Sitzungen kostet sie ein stat() auf secrets.yaml und höchstens alle
      10 min pro Sitzung ein kleines Schreiben von sessions.json – kurz genug für die Ereignisschleife.
    """

    def __init__(
        self, token: str, lockout: Lockout | None = None, sessions: SessionChecker | None = None
    ) -> None:
        self._token = token.encode()
        self.lockout = lockout or Lockout()
        self.sessions = sessions

    async def __call__(self, request: Request) -> None:
        ip = request.client.host if request.client else "unbekannt"
        header = request.headers.get("authorization", "")
        if not header.strip():
            raise HTTPException(status_code=401, detail="Token fehlt.", headers={"WWW-Authenticate": "Bearer"})
        left = self.lockout.remaining(ip)
        if left > 0:
            raise HTTPException(
                status_code=429,
                detail=f"Zu viele Fehlversuche. Gesperrt für {int(left) + 1} s.",
                headers={"Retry-After": str(int(left) + 1)},
            )
        scheme, _, supplied = header.partition(" ")
        supplied = supplied.strip()
        well_formed = scheme.lower() == "bearer" and bool(supplied)
        if well_formed and hmac.compare_digest(supplied.encode(), self._token):
            self.lockout.success(ip)
            request.state.auth = {"kind": "token", "username": None}
            return
        if well_formed and self.sessions is not None:
            status, username = self.sessions.check(supplied)
            if status == "valid":
                self.lockout.success(ip)
                request.state.auth = {"kind": "session", "username": username}
                return
            if status == "ended":
                raise HTTPException(
                    status_code=401, detail=SESSION_ENDED, headers={"WWW-Authenticate": "Bearer"}
                )
        self.lockout.fail(ip)
        raise HTTPException(
            status_code=401,
            detail="Token ungültig." if well_formed else "Token fehlt.",
            headers={"WWW-Authenticate": "Bearer"},
        )
