"""FastAPI-App: JARVIS-Oberfläche, Tool-Endpunkte, Chat, Stimme (/api/voice/*), Anmeldung (/api/login)."""

from __future__ import annotations

import logging
import os
import sys
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any, Callable

import anyio
import httpx
from fastapi import APIRouter, Body, Depends, FastAPI, Request
from fastapi.responses import FileResponse, JSONResponse
from pydantic import BaseModel, ConfigDict, Field, ValidationError

from app import fallback, login
from app.auth import SecretsUnreadable, TokenAuth, load_or_create_token
from app.config import PROJECT_DIR, AppConfig, ConfigError, config_warnings, load_config
from app.llm import OllamaAgent
from app.netguard import NetGuardMiddleware
from app.tools import register_all
from app.tools.registry import Registry, ToolArgumentError, ToolContext, ToolError, ToolNotFound
from app.voice import VoiceService
from app.voice.stt import STTError, STTUnavailable, read_upload

log = logging.getLogger("jarvis")

WEB_INDEX = PROJECT_DIR / "web" / "index.html"
# Spracherkennung: eine läuft, eine wartet – weitere bekommen sofort 503, bevor der Upload gelesen wird.
STT_MAX_ACTIVE = 2
STT_BUSY = "Die Spracherkennung ist gerade beschäftigt – bitte gleich noch einmal."
# Anmeldung: Body höchstens 4 KB (vor dem Parsen), eine Hash-Berechnung läuft, eine wartet, weitere → 503.
LOGIN_BODY_LIMIT = 4096
LOGIN_MAX_ACTIVE = 2
LOGIN_FAILED = "Name oder Passwort falsch."
LOGIN_BUSY = "Gerade läuft schon eine Anmeldung – bitte gleich noch einmal versuchen."
LOGIN_INVALID = 'Ungültige Anfrage: erwartet JSON {"username": "...", "password": "..."}.'
LOGIN_NOT_SET_UP = (
    "Kein Login eingerichtet. Am PC Install.cmd erneut ausführen oder im JARVIS-Ordner "
    "'.venv\\Scripts\\python.exe -m app.setup_wizard login --secrets secrets.yaml' ausführen. "
    "Bis dahin mit dem API-Token anmelden."
)


class ChatRequest(BaseModel):
    message: str = Field(min_length=1, max_length=500)
    # Antwort am PC vorlesen? None = Vorgabe voice.tts.speak_replies
    speak: bool | None = None


class SpeakRequest(BaseModel):
    model_config = ConfigDict(extra="forbid")
    text: str = Field(min_length=1, max_length=1000)


class LoginRequest(BaseModel):
    # strict: keine Umwandlung von Zahlen o. Ä. in Text. Leere Felder sind kein Rateversuch → 422.
    model_config = ConfigDict(extra="forbid", strict=True)
    username: str = Field(min_length=1, max_length=256)
    password: str = Field(min_length=1, max_length=1024)


def _error(message: str, status_code: int) -> JSONResponse:
    return JSONResponse({"ok": False, "error": message}, status_code=status_code)


def create_app(
    config: AppConfig,
    *,
    secrets_path: Path,
    state_dir: Path,
    http_client: httpx.AsyncClient | None = None,
    llm_client: httpx.AsyncClient | None = None,
    voice: VoiceService | None = None,
    announce: Callable[[str], None] = print,
) -> FastAPI:
    token = load_or_create_token(secrets_path, announce)
    state_dir.mkdir(parents=True, exist_ok=True)
    sessions = login.SessionStore(state_dir / login.SESSIONS_FILE, secrets_path)
    auth = TokenAuth(token, sessions=sessions)
    configured = sessions.current_login()
    log.info(
        "Anmeldung mit Name/Passwort: %s.",
        f"eingerichtet für {configured['username']}" if configured else "nicht eingerichtet (nur API-Token)",
    )

    # trust_env=False: Geräte im LAN nie über einen System-Proxy ansprechen.
    http = http_client or httpx.AsyncClient(timeout=5, trust_env=False)
    llm_http = llm_client or httpx.AsyncClient(timeout=config.llm.timeout, trust_env=False)
    ctx = ToolContext(config=config, http=http, state_dir=state_dir)
    # Ollama-Client (lokal, ohne System-Proxy) auch für screen_describe – getrennt vom Geräte-Client.
    ctx.extras["llm_http"] = llm_http
    registry = Registry(ctx)
    register_all(registry)
    agent = OllamaAgent(config.llm, registry, llm_http)
    voice = voice or VoiceService.from_config(config, state_dir)

    @asynccontextmanager
    async def lifespan(_app: FastAPI):
        yield
        sessions.flush()
        await anyio.to_thread.run_sync(voice.close)
        await http.aclose()
        if llm_http is not http:
            await llm_http.aclose()

    app = FastAPI(title="JARVIS", docs_url=None, redoc_url=None, openapi_url=None, lifespan=lifespan)
    app.add_middleware(NetGuardMiddleware, networks=config.server.allowed_networks)
    app.state.registry = registry
    app.state.agent = agent
    app.state.auth = auth
    app.state.sessions = sessions
    app.state.voice = voice

    @app.exception_handler(ToolNotFound)
    async def _not_found(_req: Request, exc: ToolNotFound):
        return JSONResponse({"ok": False, "error": str(exc)}, status_code=404)

    @app.exception_handler(ToolArgumentError)
    async def _bad_args(_req: Request, exc: ToolArgumentError):
        return JSONResponse({"ok": False, "error": str(exc)}, status_code=422)

    @app.exception_handler(ToolError)
    async def _tool_error(_req: Request, exc: ToolError):
        return JSONResponse({"ok": False, "error": str(exc)}, status_code=400)

    @app.get("/", include_in_schema=False)
    async def index():
        return FileResponse(WEB_INDEX, media_type="text/html; charset=utf-8")

    @app.get("/api/health")
    async def health():
        return {"status": "ok"}

    api = APIRouter(prefix="/api", dependencies=[Depends(auth)])
    _add_login_routes(app, api, sessions)

    @api.get("/status")
    async def status(request: Request):
        auth_info = getattr(request.state, "auth", None) or {"kind": "token", "username": None}
        return {"server": "ok", "llm": await agent.status(), "auth": auth_info}

    @api.get("/tools")
    async def list_tools():
        return {"tools": registry.describe()}

    @api.post("/tools/{name}")
    async def run_tool(name: str, args: dict[str, Any] | None = Body(default=None)):
        result = await registry.execute(name, args or {}, source="ui")
        return {"ok": True, "tool": name, "result": result}

    @api.post("/confirm/{confirm_id}")
    async def confirm(confirm_id: str):
        from app.tools import pc

        result = await pc.confirm(ctx, confirm_id)
        return {"ok": True, "result": result}

    @api.post("/chat")
    async def chat(req: ChatRequest):
        response = await answer_chat(req.message, agent, registry, config)
        wanted = voice.tts.speak_replies if req.speak is None else req.speak
        # speak() reiht nur ein und kehrt sofort zurück – die HTTP-Antwort wartet nie auf die Stimme.
        response["spoken"] = bool(wanted) and voice.tts.speak(str(response.get("reply") or ""))
        return response

    # --- Stimme ------------------------------------------------------------------------
    @api.get("/voice/status")
    async def voice_status():
        return await anyio.to_thread.run_sync(voice.status)

    @api.post("/voice/speak")
    async def voice_speak(req: SpeakRequest):
        reason = voice.tts.unavailable_reason()
        if reason:
            return _error(reason, 503)
        if not voice.tts.speak(req.text):
            return _error("Kein Text zum Sprechen.", 400)
        return {"ok": True, "queued": True}

    @api.post("/voice/stop")
    async def voice_stop():
        voice.tts.stop()
        return {"ok": True}

    stt_gate = {"active": 0, "limiter": None}

    @api.post("/voice/stt")
    async def voice_stt(request: Request):
        # Kein UploadFile-Parameter: FastAPI würde den Body sonst schon VOR der Token-Prüfung lesen.
        try:
            voice.stt.check_basic()  # 503 ohne den Upload überhaupt zu lesen
            if stt_gate["active"] >= STT_MAX_ACTIVE:
                raise STTUnavailable(STT_BUSY)
            stt_gate["active"] += 1
            try:
                data, content_type = await read_upload(request)
                # Eigener Limiter (1 Thread): Dekodieren + Erkennen belegen nie den allgemeinen Thread-Pool, den
                # die übrigen Routen brauchen; die wartende Anfrage wartet hier ohne Thread.
                if stt_gate["limiter"] is None:
                    stt_gate["limiter"] = anyio.CapacityLimiter(1)
                return await anyio.to_thread.run_sync(
                    voice.stt.transcribe, data, content_type, limiter=stt_gate["limiter"]
                )
            finally:
                stt_gate["active"] -= 1
        except STTError as exc:
            return _error(str(exc), exc.status_code)

    app.include_router(api)
    return app


def _retry_later(message: str, seconds: float) -> JSONResponse:
    wait = str(int(seconds) + 1)
    return JSONResponse({"ok": False, "error": message}, status_code=429, headers={"Retry-After": wait})


async def _read_limited(request: Request, limit: int) -> bytes | None:
    """Body bis `limit` Bytes; None, sobald er größer ist (vor dem Parsen, ohne alles zu lesen)."""
    declared = request.headers.get("content-length")
    if declared is not None:
        try:
            if int(declared) > limit:
                return None
        except ValueError:
            pass  # unten mitzählen
    body = bytearray()
    async for chunk in request.stream():
        body.extend(chunk)
        if len(body) > limit:
            return None
    return bytes(body)


def _add_login_routes(app: FastAPI, api: APIRouter, sessions: login.SessionStore) -> None:
    """GET /api/auth/info und POST /api/login ohne Token, POST /api/logout mit Token.

    Falsche Anmeldungen zählen in dieselbe Sperre pro IP wie falsche Tokens (app.state.auth.lockout, zur
    Laufzeit nachgeschlagen) und zusätzlich in eine globale Bremse (app.state.login_budget). Während einer
    Sperre wird gar nicht gerechnet. scrypt braucht 128 MiB: Es rechnet höchstens eine Anmeldung (eigener
    CapacityLimiter, nie der allgemeine Thread-Pool), eine wartet, weitere bekommen sofort 503.
    """
    budget = login.LoginBudget()
    gate: dict[str, Any] = {"active": 0, "limiter": None}
    app.state.login_budget = budget
    app.state.login_gate = gate

    def locked_message(ip: str, lockout) -> tuple[str, float] | None:
        left = lockout.remaining(ip)
        if left > 0:
            return f"Zu viele Fehlversuche. Gesperrt für {int(left) + 1} s.", left
        left = budget.remaining()
        if left > 0:
            minutes = int(left // 60) + 1
            return (
                f"Zu viele fehlgeschlagene Anmeldungen – Anmelden ist für etwa {minutes} min gesperrt. "
                "Der API-Token funktioniert weiter.",
                left,
            )
        return None

    @app.get("/api/auth/info")
    async def auth_info():
        return {"login": sessions.current_login() is not None}

    @app.post("/api/login")
    async def do_login(request: Request):
        ip = request.client.host if request.client else "unbekannt"
        lockout = request.app.state.auth.lockout
        locked = locked_message(ip, lockout)
        if locked:
            return _retry_later(*locked)
        media_type = request.headers.get("content-type", "").split(";", 1)[0].strip().lower()
        if media_type != "application/json":
            return _error("Content-Type muss application/json sein.", 415)
        body = await _read_limited(request, LOGIN_BODY_LIMIT)
        if body is None:
            return _error(f"Anfrage zu groß (höchstens {LOGIN_BODY_LIMIT} Bytes).", 413)
        try:
            creds = LoginRequest.model_validate_json(body)
        except ValidationError:
            return _error(LOGIN_INVALID, 422)
        current, fp = sessions.current()
        if current is None or fp is None:
            return _error(LOGIN_NOT_SET_UP, 409)
        if gate["active"] >= LOGIN_MAX_ACTIVE:
            return _error(LOGIN_BUSY, 503)

        def attempt() -> bool | None:
            # Erneut prüfen: Während diese Anmeldung gewartet hat, kann die IP gesperrt worden sein.
            if locked_message(ip, lockout):
                return None
            ok = login.check_credentials(current, creds.username, creds.password)
            if not ok:
                # Noch im Worker zählen: Die nächste wartende Anmeldung (gleicher Limiter) sieht die Sperre bzw.
                # die globale Bremse dann schon, bevor sie rechnet.
                lockout.fail(ip)
                budget.fail()
            return ok

        gate["active"] += 1
        try:
            if gate["limiter"] is None:
                gate["limiter"] = anyio.CapacityLimiter(1)
            ok = await anyio.to_thread.run_sync(attempt, limiter=gate["limiter"])
        finally:
            gate["active"] -= 1
        if ok is None:
            locked = locked_message(ip, lockout)
            return _retry_later(*(locked or ("Zu viele Fehlversuche.", 0)))
        if not ok:
            log.warning("Anmeldung fehlgeschlagen (Absender %s).", ip)
            return _error(LOGIN_FAILED, 401)
        lockout.success(ip)
        if sessions.current()[1] != fp:
            # secrets.yaml wurde während des Rechnens geändert (z. B. neues Passwort) – nicht mehr gültig.
            return _error(LOGIN_FAILED, 401)
        label = login.summarize_user_agent(request.headers.get("user-agent", ""))
        token = sessions.create(fp, label)
        log.info("Angemeldet als %s (%s).", current["username"], label)
        return JSONResponse(
            {"ok": True, "token": token, "username": current["username"], "expires_days": login.SESSION_DAYS},
            headers={"Cache-Control": "no-store"},
        )

    @api.post("/logout")
    async def do_logout(request: Request):
        # Nur die Sitzung DIESER Anfrage; mit dem API-Token passiert nichts (revoked: false).
        info = getattr(request.state, "auth", None) or {}
        revoked = False
        if info.get("kind") == "session":
            supplied = request.headers.get("authorization", "").partition(" ")[2].strip()
            revoked = sessions.revoke(supplied)
        return {"ok": True, "revoked": revoked}


async def answer_chat(message: str, agent: OllamaAgent, registry: Registry, config: AppConfig) -> dict:
    """LLM fragen; wenn das nicht geht (und noch nichts ausgeführt wurde), Regel-Parser nutzen."""
    llm_error = None
    if config.llm.usable:
        outcome = await agent.chat(message)
        if outcome.ok:
            return outcome.as_response()
        if outcome.tool_calls:
            # Es wurde schon etwas ausgeführt – nicht per Fallback doppelt ausführen.
            outcome.reply = f"Teilweise erledigt, dann Fehler: {outcome.error}"
            return outcome.as_response()
        llm_error = outcome.error
    elif config.llm.force_fallback or not config.llm.enabled:
        llm_error = "LLM deaktiviert (Konfiguration)."
    else:
        llm_error = "Kein Modell konfiguriert (llm.model ist TODO)."
    response = await fallback.handle(message, registry)
    response["llm_error"] = llm_error
    return response


def _default_app() -> FastAPI:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s: %(message)s")
    try:
        config = load_config()
    except ConfigError as exc:
        print(f"\nJARVIS kann nicht starten:\n{exc}\n", file=sys.stderr)
        raise SystemExit(2) from None
    for warning in config_warnings(config):
        log.warning(warning)
    try:
        return create_app(
            config,
            secrets_path=Path(os.environ.get("JARVIS_SECRETS", PROJECT_DIR / "secrets.yaml")),
            state_dir=Path(os.environ.get("JARVIS_STATE", PROJECT_DIR / "state")),
        )
    except SecretsUnreadable as exc:
        print(f"\nJARVIS kann nicht starten:\n{exc}\n", file=sys.stderr)
        raise SystemExit(2) from None


_app: FastAPI | None = None


def __getattr__(name: str):
    # `uvicorn app.main:app` lädt die App erst beim Zugriff – Tests können create_app()
    # importieren, ohne dass eine config.yaml gelesen oder ein Token erzeugt wird.
    global _app
    if name == "app":
        if _app is None:
            _app = _default_app()
        return _app
    raise AttributeError(name)
