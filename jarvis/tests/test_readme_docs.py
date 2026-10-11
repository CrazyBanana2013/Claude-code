"""README stimmt mit dem Verhalten überein (Meldungen, Grenzen, Bedienung) – Funde aus dem Review der PC-Steuerung."""

import re

from app import llm
from app.config import PROJECT_DIR
from app.tools import desktop

README = (PROJECT_DIR / "README.md").read_text(encoding="utf-8")


def section(number: int) -> str:
    match = re.search(rf"^## {number}\. .*?(?=^## )", README, re.M | re.S)
    assert match, f"Abschnitt {number} fehlt"
    return match.group(0)


def troubleshooting_row(text: str) -> str:
    rows = [line for line in README.splitlines() if line.startswith("|") and text in line]
    assert rows, text
    return rows[0]


def test_quoted_messages_match_the_code():
    assert desktop.MEDIA_LOCKED in README
    assert llm.BLOCKED_MESSAGE.split(" – ")[0] in README
    assert llm.URL_NOT_NAMED_MESSAGE.split(". ")[0] in README
    assert "wartet in der Taskleiste (blinkt)" in README
    assert "hatte kein Fenster zum Schließen" in README


def test_worst_case_names_everything_an_injected_model_could_do():
    s9, s10 = section(9), section(10)
    for part in ("Skripte", "Licht", "100 %", "Bestätigen"):
        assert part in s9, part
    assert "Musik pausiert, ein Programm aus deiner Liste startet, der PC sperrt" not in s9  # alte, zu knappe Liste
    flat10 = " ".join(s10.split())
    assert "jede Aktion" in flat10 and "erscheint also kein Bestätigen-Dialog" in flat10


def test_allowlist_side_effect_is_documented_where_fritzbox_is_suggested():
    assert "NUR noch die dort eingetragenen Domains" in section(9)
    assert "NUR noch die eingetragenen Domains" in troubleshooting_row("fritz.box")


def test_focus_limits_are_described_honestly():
    s9 = section(9)
    assert "fast immer" in s9 and "Taskleiste" in s9


def test_tailscale_serve_section_matches_lockout_and_setup():
    s12 = section(12)
    assert "auch die mit dem richtigen Token" in s12 and "verlängern" in s12
    assert "kommt immer durch" not in s12  # die Sperre gilt auch für den richtigen Token
    assert "server.port" in s12 and "JARVIS-Adresse" in s12 and "wake" in s12
    assert "X-Forwarded-For" in s12


def test_voice_hints_need_no_uv_in_path_and_name_the_folder():
    s11 = section(11)
    assert "-InstallVoice" in s11 and 'cd "$env:LOCALAPPDATA\\JARVIS"' in s11
    assert not re.search(r"^uv sync", s11, re.M), "nacktes uv sync – uv liegt nicht im PATH"
    assert "uv sync" not in troubleshooting_row("Paket faster-whisper fehlt")
    assert "Visual C++" in README


def test_mic_discard_and_vision_off_are_documented():
    assert "„Verwerfen“" in section(11) and "Hintergrund" in section(11)
    assert "Ausschalten" in section(10) and "`aus`" in section(10)
    assert "`aus` ab" in section(1)


def test_login_section_matches_the_code():
    """Abschnitt 4 beschreibt die Anmeldung mit Name + Passwort mit den Werten aus app/login.py."""
    from app import auth, login, main, setup_wizard

    s4 = " ".join(section(4).split())
    assert setup_wizard.LOGIN_COMMAND in s4 and "--remove" in s4
    assert 'cd "$env:LOCALAPPDATA\\JARVIS"' in s4 and "Install.cmd" in s4 and "Schritt 6" in s4
    assert f"{login.SESSION_DAYS} Tage ab der letzten Nutzung" in s4
    assert f"Höchstens {login.MAX_SESSIONS} Sitzungen" in s4
    assert f"Mehr als {login.GLOBAL_MAX_FAILURES} falsche Anmeldungen in {login.GLOBAL_WINDOW // 60} Minuten" in s4
    assert f"Nach {auth.MAX_FAILURES} Fehlversuchen" in s4 and f"{auth.LOCKOUT_SECONDS} s gesperrt" in s4
    assert f"Name 1 bis {login.USERNAME_MAX} Zeichen" in s4
    assert f"Passwort {login.PASSWORD_MIN} bis {login.PASSWORD_MAX} Zeichen" in s4
    assert "alle Sitzungen enden sofort" in s4 and "Abmelden" in s4 and "Passwort vergessen?" in s4
    assert "Mit API-Token anmelden" in s4 and main.LOGIN_FAILED in s4
    assert "unverschlüsselt" in s4 and "tailscale serve" in s4 and "Keine Cookies" in s4
    assert "sessions.json" in s4 and "SHA-256" in s4
    # Installer-Schritt und Sicherheit
    assert "-Yes` fragt er nichts" in " ".join(section(1).split())
    assert "/api/login" in README and "scrypt" in README


def test_login_troubleshooting_rows_quote_the_server():
    from app import auth, main

    assert "(401)" in troubleshooting_row(main.LOGIN_FAILED)
    assert "(401)" in troubleshooting_row(auth.SESSION_ENDED)
    assert "(409)" in troubleshooting_row(main.LOGIN_NOT_SET_UP.split(". ")[0])
    assert "(503)" in troubleshooting_row(main.LOGIN_BUSY)
    assert "(429)" in troubleshooting_row("Zu viele fehlgeschlagene Anmeldungen – Anmelden ist für etwa")
    assert "Passwörter" in troubleshooting_row("HTTP 429")


def test_login_setup_command_is_the_same_everywhere():
    """Server (409), Assistent, Installer, Oberfläche und README nennen denselben Befehl."""
    from app import main, setup_wizard

    command = setup_wizard.LOGIN_COMMAND
    assert command in main.LOGIN_NOT_SET_UP
    assert command in (PROJECT_DIR / "web" / "index.html").read_text(encoding="utf-8")
    lib = (PROJECT_DIR / "scripts" / "installer-lib.ps1").read_text(encoding="utf-8")
    assert f"return '{command}'" in lib
    assert command in README
