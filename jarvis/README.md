# JARVIS – lokaler Assistent für PC, LED-Strip, Zimmersensoren und Skripte

Ein kleiner Webserver auf dem Windows-PC mit einer JARVIS-Oberfläche fürs Handy im Stil
der Filme: In der Mitte dreht sich ein Arc-Reaktor im Partikel-Strudel, Arme führen zu den
Knoten Licht, Klima, Skripte, PC und System (antippen öffnet das jeweilige Bedienfeld:
Helligkeit, Farbe, Effekte, Temperatur, Skripte starten/stoppen, PC herunterfahren), dazu ein
Befehls-Chat. Ein kleines **lokales** Ollama-Modell übersetzt Sätze wie „Licht auf 40 % und
blau“ in Tool-Aufrufe. Ohne Ollama übernimmt ein Regel-Parser die Kernbefehle; die Buttons
brauchen das Modell ohnehin nicht.

Dazu kommen **feste PC-Aktionen** (Lautstärke, Medientasten, PC sperren, Webseite öffnen, Programme
aus einer festen Liste starten/schließen/nach vorne holen – bewusst *keine* freie Maus-/Tastatursteuerung,
siehe [Abschnitt 9](#9-pc-steuerung-feste-aktionen)), **„Bildschirm beschreiben“** durch ein lokales
Ollama-Vision-Modell (das Bild verlässt den PC nie, [Abschnitt 10](#10-bildschirm-beschreiben)) und eine
**Stimme**: JARVIS spricht seine Antworten über die PC-Lautsprecher (Windows-Sprachausgabe, offline), und
der Mikrofon-Knopf erkennt Sprache lokal mit Whisper ([Abschnitt 11](#11-stimme-sprachausgabe-und-spracheingabe)).

> [!CAUTION]
> **Niemals Port 8765 in der FRITZ!Box (oder einem anderen Router) freigeben.**
> JARVIS ist nur fürs Heimnetz und für Tailscale gedacht. Von unterwegs kommst du über
> Tailscale (VPN) an den Server, nicht über eine Portfreigabe. Zusätzlich lehnt der Server
> jede Anfrage ab, die nicht aus 127.0.0.0/8, 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 oder
> 100.64.0.0/10 (Tailscale) kommt.

## Inhalt

- [Was wo liegt](#was-wo-liegt)
- [1. Installation](#1-installation)
- [2. Konfiguration](#2-konfiguration-configyaml)
- [3. Modell auswählen](#3-modell-auswählen)
- [4. Erster Start, Anmeldung und Token](#4-erster-start-anmeldung-und-token)
- [5. Windows-Firewall](#5-windows-firewall)
- [6. Tailscale](#6-tailscale-auf-pc-und-handy)
- [7. Autostart](#7-autostart)
- [8. Handy-Launcher wake.html](#8-handy-launcher-wakehtml)
- [9. PC-Steuerung (feste Aktionen)](#9-pc-steuerung-feste-aktionen)
- [10. Bildschirm beschreiben](#10-bildschirm-beschreiben)
- [11. Stimme: Sprachausgabe und Spracheingabe](#11-stimme-sprachausgabe-und-spracheingabe)
- [12. Spracheingabe am Handy (Tailscale HTTPS)](#12-spracheingabe-am-handy-tailscale-https)
- [13. Test-Checkliste](#13-test-checkliste)
- [Bedienung](#bedienung)
- [Sicherheit](#sicherheit)
- [Entwicklung und Tests](#entwicklung-und-tests)
- [Fehlerbehebung](#fehlerbehebung)

## Was wo liegt

| Pfad | Zweck |
|---|---|
| `app/main.py` | FastAPI-App: Routen `/`, `/api/health`, `/api/auth/info`, `/api/login`, `/api/logout`, `/api/status`, `/api/tools`, `/api/tools/{name}`, `/api/confirm/{id}`, `/api/chat`, `/api/voice/status`, `/api/voice/speak`, `/api/voice/stop`, `/api/voice/stt` |
| `Install.cmd`, `Uninstall.cmd` | Installer und Deinstallation per Doppelklick (rufen `scripts\install.ps1` bzw. `scripts\uninstall.ps1` auf) |
| `app/__main__.py` | `python -m app` – startet mit Host/Port aus `config.yaml`; solange der Server läuft, steht seine PID in `state/server.pid` |
| `app/setup_wizard.py` | Einrichtungsassistent (`configure`, `token`, `login`, `info`), vom Installer aufgerufen |
| `app/ollama_models.py` | Liest die installierten Ollama-Modelle und ihre Fähigkeiten (`tools`, `vision`) – nur lesend |
| `app/config.py` | Laden und Prüfen von `config.yaml` |
| `app/auth.py` | API-Token, Sperre nach Fehlversuchen, Lesen/Schreiben von `secrets.yaml` |
| `app/login.py` | Anmeldung mit Benutzername + Passwort (scrypt-Hash in `secrets.yaml`), Sitzungen in `state/sessions.json` |
| `app/netguard.py` | IP-Filter (nur LAN/Tailscale) |
| `app/tools/` | Tools: `pc.py`, `led.py`, `sensors.py`, `scripts.py`, `desktop.py` (feste PC-Aktionen), `screen.py` (Bildschirm beschreiben), `registry.py` |
| `app/voice/` | Stimme: `tts.py` (Windows-Sprachausgabe), `stt.py` (Whisper-Spracheingabe, auch `python -m app.voice.stt --download/--check`) |
| `app/llm.py` | Ollama-Agent (`/api/chat` mit Tools) |
| `app/fallback.py` | Regel-Parser ohne LLM |
| `web/index.html` | JARVIS-Oberfläche (eine Datei, keine externen Ressourcen) |
| `launcher/wake.html` | Handy-Seite: PC per Wake-on-LAN starten, dann zu JARVIS |
| `scripts/` | `install.ps1`, `uninstall.ps1`, `installer-lib.ps1` (gemeinsame Funktionen), `start.ps1`, `start-hidden.ps1` (Startmenü „JARVIS starten“), `install_autostart.ps1`, `stop.ps1`, `probe.py`, `pick_model.py` |
| `scripts/build_installer.py` | Baut das Release-Paket `dist/JARVIS-Setup-<version>.zip` (siehe [Entwicklung](#entwicklung-und-tests)) |
| `requirements.txt` | Paketliste mit Hashes für die Installation ohne uv (`pip --require-hashes`), erzeugt aus `uv.lock` |
| `requirements-voice.txt` | dasselbe plus das optionale Extra `voice` (faster-whisper) für die Spracheingabe |
| `config.example.yaml` | Vorlage – die echte `config.yaml` und `secrets.yaml` werden nie committet |

## 1. Installation

### Mit dem Installer (empfohlen)

Der Installer richtet JARVIS **pro Benutzer** ein, ganz ohne Adminrechte.

1. **Holen** – eine der drei Möglichkeiten:
   - **Ohne Werkzeuge:** auf GitHub die Repository-Seite öffnen, den Branch mit dem Installer wählen
     (Ordner `jarvis` enthält `Install.cmd`), dann *Code* → *Download ZIP*. Nach dem Entpacken liegt
     `Install.cmd` im Unterordner `jarvis`.
   - **Release-Paket** `JARVIS-Setup-<version>.zip` (samt `.sha256`), sobald es unter *Releases*
     veröffentlicht ist – oder selbst gebaut mit `scripts\build_installer.py` (siehe
     [Entwicklung](#entwicklung-und-tests)).
   - **Repository klonen** (braucht git); `Install.cmd` liegt dann im Ordner `jarvis`.
2. **ZIP freigeben, dann entpacken:** Rechtsklick auf die ZIP-Datei → *Eigenschaften* → unten bei
   „Sicherheit“ **Zulassen** anhaken → *OK*. Danach Rechtsklick → *Alle extrahieren …* – am besten
   nach `C:\JARVIS-Setup`, **nicht** in Desktop oder Dokumente, wenn diese mit OneDrive
   synchronisiert werden (dort sind Dateien oft nur „online verfügbar“; der Installer bricht dann mit
   einem Hinweis ab). Schon entpackt, ohne freizugeben? Dann fragt Windows beim Doppelklick „Datei
   öffnen – Sicherheitswarnung“: auf **Ausführen** klicken; bei SmartScreen („Der Computer wurde durch
   Windows geschützt“) auf **Weitere Informationen** → **Trotzdem ausführen**. Das ist unbedenklich:
   Das Paket ist nicht signiert, die Prüfsumme steht in der `.sha256`-Datei, und der Installer
   entfernt die Download-Markierung an den installierten Dateien selbst.
3. **Doppelklick auf `Install.cmd`** im entpackten Ordner – **nicht** „Als Administrator
   ausführen“. Läuft das Fenster mit Adminrechten, bricht der Installer ab: JARVIS soll unter deinem
   normalen Konto laufen (Notbremse für Ausnahmen: `Install.cmd -AllowAdmin`).

**Was der Installer fragt** (Enter nimmt jeweils den Vorschlag):

- **uv** fehlt? Dann sagt er zuerst, ob ein passendes Python (3.11 oder neuer) da ist, und fragt,
  ob er den offiziellen uv-Installer von astral.sh laden darf (Vorgabe: **Nein**; `-Yes` lädt uv nie,
  dafür gibt es `-InstallUv`). uv bringt bei Bedarf ein eigenes Python mit (von GitHub, siehe Tabelle
  unten). Ohne Zustimmung nimmt er `python -m venv` + `pip` mit der Hash-geprüften
  `requirements.txt` – dafür muss Python 3.11 oder neuer installiert sein. Fehlt es, bricht er mit
  einer Anleitung ab. Python ohne Adminrechte: python.org-Installer, auf der ersten Seite den Haken bei
  „Use admin privileges when installing py.exe“ **entfernen**, dann „Install Now“ – oder der „Python
  install manager“ von python.org. **Python aus dem Microsoft Store funktioniert hier nicht** (Windows
  leitet dessen Dateien unter AppData in einen eigenen, für den Installer unsichtbaren Ordner um).
  Am einfachsten ist die Zustimmung zum uv-Download.
- **Einrichtungsassistent** (bei der ersten Installation), acht Schritte: WLED-Adresse, ESPHome-Gerät und
  Sensornamen, CS2-Skript (Pfad; der Startbefehl wird vorgeschlagen), Ollama-Modell, Port, dann
  **Vision-Modell** für „Bildschirm beschreiben“ (Liste der installierten Modelle mit Fähigkeit `vision`),
  **PC-Steuerung** (ein/aus; zeigt die Programmliste, bietet gefundene Programme wie Spotify, Discord, Steam,
  Firefox, Chrome oder Edge an – nur Existenzprüfung, nichts wird gestartet – und nimmt weitere `.exe` per Pfad
  auf) und **Stimme** (Sprachausgabe ein/aus; Spracheingabe ein/aus samt Whisper-Modell, mit Hinweis auf den
  Download von ca. 500 MB für das Modell `small`). Auf Wunsch testet er die Geräte kurz – nur lesend (GET),
  es wird nichts geschaltet. In Klammern steht der aktuelle Wert, Enter übernimmt ihn (auch ein von Hand eingetragenes Modell, das Ollama
  unter anderem Namen listet, z. B. `llava` = `llava:latest`). `-` überspringt einen noch nicht eingerichteten Punkt
  (bleibt TODO, JARVIS startet trotzdem) bzw. setzt einen schon eingerichteten Wert auf TODO zurück – außer beim
  Sprach- und Vision-Modell (Schritte 4 und 6): Dort heißt `-` „unverändert lassen“; „Bildschirm beschreiben“
  schaltest du in Schritt 6 mit `aus` ab. Gespeichert wird erst nach einer Zusammenfassung; alle Werte, die er nicht abfragt
  (Stimme, Sprechtempo, erlaubte Domains, Bildgröße …), bleiben, wie sie sind. **Strg+C** bricht ab:
  `config.yaml` bleibt unverändert, Windows fragt danach „Batchvorgang abbrechen (J/N)?“ – mit J bestätigen
  und `Install.cmd` später einfach erneut starten.
- **Anmeldung mit Benutzername und Passwort** (Schritt 6, direkt nach dem API-Token) – damit du am Handy nicht
  den 43 Zeichen langen Token abtippen musst. „Benutzername (Enter = überspringen)“: 1 bis 32 Zeichen aus
  `A-Z a-z 0-9 . _ -`; Enter lässt die Anmeldung weg (dann wie bisher nur mit dem Token). Danach das Passwort
  zweimal (8 bis 256 Zeichen, wird nicht angezeigt). Bei einem Update behält Enter den bisherigen Namen bzw. das
  bisherige Passwort. Mit `-Yes` fragt er nichts und lässt die Anmeldung, wie sie ist. Details, Ändern und
  Entfernen: [Abschnitt 4](#4-erster-start-anmeldung-und-token).
- **Spracheingabe** (Schritt 7, nur wenn sie im Assistenten eingeschaltet wurde): „Zusatzpaket für die
  Spracheingabe jetzt installieren?“ (faster-whisper, ca. 90 MB von pypi.org, Versionen und Prüfsummen fest)
  und „Whisper-Modell … jetzt herunterladen?“ (einmalig von Hugging Face, `small` ca. 500 MB) – Vorgabe
  jeweils Ja, weil du die Spracheingabe gerade selbst eingeschaltet hast. `-Yes` lädt hier nie etwas
  (dafür `-InstallVoice`). Schlägt ein Download fehl, läuft die Installation trotzdem durch; der
  Mikrofon-Knopf sagt dann, was fehlt. Details: [Abschnitt 11](#11-stimme-sprachausgabe-und-spracheingabe).
- **Einstellungen übernehmen?** – nur, wenn im Zielordner schon `config.yaml`/`secrets.yaml` ohne
  Installationsmarker liegen (Vorgabe: Nein), oder wenn du `Install.cmd` aus einem Repo-Ordner mit
  eigener `config.yaml` startest ([Umstieg](#umstieg-von-der-manuellen-einrichtung)).
- **Autostart** bei jeder Anmeldung, ohne Fenster (Vorgabe: Ja).
- **Firewall-Befehle** in die Zwischenablage kopieren (Vorgabe: Nein).

Kurz vor dem Start kann Windows fragen, ob „Python“ Netzwerkzugriff bekommt („Zugriff zulassen?“).
Ohne Adminrechte kannst du das nicht erlauben – **Abbrechen** ist in Ordnung, Windows legt dann aber
Block-Regeln an; wie du sie entfernst, steht in [Abschnitt 5](#5-windows-firewall).

Am Ende stehen da: die Adressen für PC, Heimnetz und Tailscale, die noch offenen TODO-Werte und
die Firewall-Befehle für [Abschnitt 5](#5-windows-firewall). Der **API-Token** wird bei der ersten
Installation in Schritt 6 einmal angezeigt (die Zusammenfassung sagt, ob er neu ist) und steht
immer in `secrets.yaml`. Die Zeile „Anmeldung:“ zeigt den eingerichteten Benutzernamen (nie das Passwort) bzw.
„aus (nur API-Token)“ samt dem Befehl zum Einrichten. Danach läuft JARVIS schon. Klappt der Start nicht (z. B. Port belegt), steht
„installiert, aber nicht gestartet“ da, mit den letzten Zeilen aus dem Log und einem Hinweis.

**Was er am System ändert:**

| Wo | Was |
|---|---|
| `%LOCALAPPDATA%\JARVIS` | Programm, `.venv`, `config.yaml`, `secrets.yaml`, `state\` und der Installationsmarker `.jarvis-install.json` (anderer Ordner: `Install.cmd -Target D:\Tools\JARVIS`, siehe unten) |
| Startmenü → *JARVIS* | „JARVIS öffnen“, „JARVIS starten“ (mit Rückmeldung, öffnet die Oberfläche), „JARVIS beenden“, „JARVIS deinstallieren“ |
| Autostart-Ordner (`shell:startup`) | `JARVIS.lnk`, nur wenn gewünscht |
| `%USERPROFILE%\.local\bin` | uv (`uv.exe`, `uvx.exe`) – nur nach deiner Zustimmung; PATH und Profile bleiben unverändert. Der uv-Installer legt dazu `%LOCALAPPDATA%\uv\uv-receipt.json` an. |
| `%APPDATA%\uv` | nur mit uv und nur, wenn kein passendes Python da war: das von uv geladene Python (python-build-standalone von GitHub; Ort zeigt `uv python dir`) |
| `%LOCALAPPDATA%\uv\cache` bzw. `%LOCALAPPDATA%\pip\Cache` | Download-Caches von uv bzw. pip (Pakete von pypi.org) |
| `%LOCALAPPDATA%\JARVIS\state\whisper` | nur mit Spracheingabe und nach deiner Zustimmung: das Whisper-Modell (`small` ca. 500 MB, von huggingface.co), dazu in `state\whisper\.xet` Download-Cache und Logs der Hugging-Face-Bibliothek hf_xet; gehört zu deinen Daten wie `state\` und bleibt bei Updates erhalten |

**Was er nicht anfasst:** keine Adminrechte, keine Firewall-Regel und kein Netzwerkprofil (die Befehle
werden nur angezeigt), keine Aufgabenplanung, keine Registry- oder Systemeinstellungen, kein Router/keine
FRITZ!Box, kein OpenRGB, keine Ollama-Installation (nur lesende Abfrage, nie `ollama pull` – auch nicht für
das Vision-Modell), keine Tailscale-Einstellung (HTTPS fürs Handy-Mikrofon richtest du selbst ein,
[Abschnitt 12](#12-spracheingabe-am-handy-tailscale-https)). Das CS2-Skript und die Programme der
PC-Steuerung werden weder geöffnet noch gestartet – der Assistent prüft nur, ob die Dateien existieren.
Kein Konto, keine Cloud, kein Tracking. Heruntergeladen wird nur von pypi.org (Python-Pakete), astral.sh/
GitHub (uv und ggf. Python, nur nach Zustimmung) und huggingface.co (Whisper-Modell, nur nach Zustimmung).

Weitere Optionen (an `Install.cmd` anhängen, z. B. `Install.cmd -NoAutostart`):

| Option | Wirkung |
|---|---|
| `-Target <Ordner>` | anderer Installationsordner – ohne `\` am Ende angeben (`-Target "D:\Tools\JARVIS"`, nicht `"D:\Tools\JARVIS\"`: das `\"` verschluckt sonst die folgenden Optionen) |
| `-Yes` | keine Rückfragen, Vorgaben nehmen (neue `config.yaml` dann mit TODO-Werten; lädt nie uv) |
| `-NoAutostart`, `-NoShortcuts`, `-NoStart` | keinen Autostart / keine Startmenü-Einträge / Server am Ende nicht starten |
| `-InstallUv` / `-NoUv` | uv ohne Rückfrage laden / uv gar nicht verwenden (venv + pip) |
| `-InstallVoice` | Zustimmung im Voraus: Ist die Spracheingabe in `config.yaml` eingeschaltet, Zusatzpaket und Whisper-Modell ohne Rückfrage laden (auch mit `-Yes`) |

**Anderer Zielordner (`-Target`):** Der Ordner muss leer sein, neu angelegt werden oder schon eine
JARVIS-Installation enthalten – in einen fremden, nicht leeren Ordner installiert der Installer
nicht (gleichnamige Dateien würden sonst überschrieben); dann einen Unterordner nehmen, z. B.
`-Target "D:\Tools\JARVIS"`. Liegt der Ordner außerhalb deines Benutzerprofils, könnten andere Konten
des PCs dort meist mitlesen (auch den Token in `secrets.yaml`) und Programmdateien ändern: Einen neu
angelegten Ordner beschränkt der Installer deshalb auf dich (plus SYSTEM/Administratoren), sonst
wenigstens `secrets.yaml`. Empfohlen bleibt `%LOCALAPPDATA%\JARVIS`.

**Aktualisieren:** das neue Paket entpacken und dessen `Install.cmd` starten – also genauso wie
beim ersten Mal. `config.yaml`, `secrets.yaml` und `state\` werden dabei **nie** überschrieben
oder gelöscht; der Server wird vorher beendet und danach neu gestartet, Dateien der alten Version
werden entfernt. Die Frage „Konfiguration jetzt anpassen?“ startet den Assistenten erneut (Vorgabe:
Nein = nur prüfen). Das geht auch ohne neues Paket mit `Install.cmd` im Installationsordner (fehlt dort
der Installationsmarker oder ist er beschädigt, verweigert der Installer das und bittet, das Paket neu
zu entpacken – sonst wüsste er nicht, welche Dateien zu JARVIS gehören).

**Deinstallieren:** Startmenü → *JARVIS* → „JARVIS deinstallieren“ (oder `Uninstall.cmd` im
Installationsordner). Entfernt Programm, `.venv`, Startmenü-Einträge und Autostart.
`config.yaml`, `secrets.yaml` (Token) und `state\` bleiben, außer du beantwortest die Frage
„Auch Einstellungen und Daten löschen?“ mit Ja oder startest `Uninstall.cmd -Purge`. Später
lässt sich der Rest mit `Uninstall.cmd -Target "%LOCALAPPDATA%\JARVIS" -Purge` aus dem
entpackten Paket löschen – oder einfach den Ordner von Hand. Gelöscht wird nur, was laut
`.jarvis-install.json` vom Installer stammt; eigene Dateien im Ordner bleiben liegen, ebenso
Einstellungen, die schon vor der ersten Installation im Ordner lagen (auch mit `-Purge`). Programme
in Ordnern, die du selbst durch einen Link/eine Junction ersetzt hast, lässt er ebenfalls liegen.
Das Whisper-Modell der Spracheingabe liegt in `state\whisper` und geht deshalb ebenfalls nur mit `-Purge`
(oder von Hand: Ordner löschen). uv, Python und Ollama bleiben installiert. Die Download-Caches räumst du bei
Bedarf selbst auf:
`uv cache clean` und `uv python uninstall --all` (oder die Ordner aus der Tabelle oben löschen),
`python -m pip cache purge` bzw. `%LOCALAPPDATA%\pip\Cache` löschen; uv selbst entfernst du, indem du
`uv.exe` und `uvx.exe` in `%USERPROFILE%\.local\bin` und `%LOCALAPPDATA%\uv` löschst.

### Umstieg von der manuellen Einrichtung

Hast du JARVIS früher von Hand im Repo-Ordner eingerichtet (`config.yaml`, `secrets.yaml`,
`scripts\start.ps1`), dann `Install.cmd` **im Repo-Ordner `jarvis`** starten: Der Installer findet die
vorhandenen Einstellungen dort und fragt „Vorhandene Einstellungen … übernehmen?“ (Vorgabe: Ja). Er
kopiert sie nach `%LOCALAPPDATA%\JARVIS` (die Dateien im Repo bleiben, nichts wird überschrieben);
so bleibt auch der Token gleich, den das Handy schon kennt. Läuft die alte Instanz noch auf
Port 8765, zeigt Schritt 10 an, aus welchem Ordner – dort zuerst mit `scripts\stop.ps1` beenden. Ein
Autostart-Eintrag der alten Einrichtung wird auf Nachfrage auf die neue Installation umgestellt.

> Alle weiteren Befehle in dieser Anleitung (`scripts\…`, `.venv\…`) funktionieren im
> Installationsordner `%LOCALAPPDATA%\JARVIS` genauso wie im Repo-Ordner `jarvis` – vorher mit
> `cd "$env:LOCALAPPDATA\JARVIS"` dorthin wechseln. Ausnahme sind die Tests (`pytest`): Die gibt es nur
> im Repo, der Installer kopiert sie nicht.

### Manuell (ohne Installer)

Voraussetzungen: Windows, Python 3.11 oder neuer, [uv](https://docs.astral.sh/uv/), Ollama
(optional). Alles läuft unter dem normalen Benutzerkonto, Adminrechte sind nur für die
Firewall-Regel nötig (siehe unten).

Versionen prüfen (PowerShell):

```powershell
python --version
uv --version
ollama --version
ollama list
```

Im Ordner `jarvis` die virtuelle Umgebung anlegen (installiert die Pakete aus `uv.lock`
nach `.venv`, nichts global):

```powershell
cd <Pfad>\jarvis
uv sync
```

Ohne uv geht es auch mit venv (Paketversionen und Hashes aus `requirements.txt`; `pytest` und
`anyio` nur für die Tests):

```powershell
python -m venv .venv
.venv\Scripts\python.exe -m pip install --require-hashes -r requirements.txt
.venv\Scripts\python.exe -m pip install pytest anyio
```

> PowerShell-Skripte sind für Standardbenutzer oft gesperrt. Ohne Adminrechte startest du
> sie mit `powershell -ExecutionPolicy Bypass -File scripts\<name>.ps1`.

## 2. Konfiguration (`config.yaml`)

Mit dem Installer ist `config.yaml` schon angelegt. Am einfachsten änderst du sie, indem du
`Install.cmd` erneut startest und „Konfiguration jetzt anpassen?“ mit **j** beantwortest – der
Installer beendet JARVIS vorher und startet es danach neu. Den Assistenten kannst du auch direkt
starten (vorhandene Werte sind die Vorgabe, die alte Datei wird als `config.yaml.bak` gesichert):

```powershell
.venv\Scripts\python.exe -m app.setup_wizard configure --config config.yaml
```

> **Änderungen wirken erst nach einem Neustart** von JARVIS (die Datei wird nur beim Start gelesen):
> Startmenü → *JARVIS* → „JARVIS beenden“, dann „JARVIS starten“. Das gilt auch, wenn du
> `config.yaml` mit Notepad änderst. Die Datei als **UTF-8** speichern (nicht „ANSI“).

Von Hand:

```powershell
copy config.example.yaml config.yaml
notepad config.yaml
```

Alle Werte mit `TODO` ersetzen. Fehlt noch etwas, startet der Server trotzdem; das
betroffene Tool meldet „noch nicht eingerichtet“. Eine `config.yaml` von Version 0.2.0 (ohne die Abschnitte
`desktop`, `vision`, `voice`) funktioniert weiter – dann gelten die Vorgaben aus `config.example.yaml`
(PC-Steuerung an mit Editor und Rechner und Webseiten öffnen, Sprachausgabe an – sie liest jede Chat-Antwort an den
PC-Lautsprechern vor, auch für Befehle vom Handy –, Vision-Modell TODO, Spracheingabe aus). Der Installer nennt das
beim Update und zeigt in der Zusammenfassung die Zeile „PC-Steuerung“.

| Abschnitt | Was eintragen |
|---|---|
| `server` | Normalerweise nichts ändern: `bind: 0.0.0.0`, `port: 8765`. |
| `llm.model` | Name des Ollama-Modells (siehe [Modell auswählen](#3-modell-auswählen)). `force_fallback: true` schaltet das LLM ab. `keep_alive: 2m` gibt den VRAM zwei Minuten nach der letzten Anfrage wieder frei. |
| `wled.base_url` | `http://<IP des WLED-ESP32>` (in der WLED-App oder der FRITZ!Box nachsehen). |
| `sensors` | Pro Messwert ein Eintrag: `base_url: http://<IP des ESPHome-ESP32>`, `entity_id` = Name der Entität **genau wie in der ESPHome-YAML** (z. B. `BME280 Temperature`). Ältere ESPHome-Firmware erwartet stattdessen die object_id (`bme280_temperature`); JARVIS probiert diese Form automatisch, wenn der Name 404 liefert. |
| `scripts` | Dein CS2-Skript: `cwd` = Ordner, `command` = **Liste** aus Programm und Argumenten (kein Shell-String). |
| `desktop` | PC-Steuerung ([Abschnitt 9](#9-pc-steuerung-feste-aktionen)): `enabled`, `allow_open_url`, `allowed_domains` (leer = alle öffentlichen Domains; **sobald etwas drinsteht, NUR noch diese**) und die feste Programmliste `apps` (`id`, `label`, `command` als Liste, `process_name`, `window_title`). |
| `vision` | „Bildschirm beschreiben“ ([Abschnitt 10](#10-bildschirm-beschreiben)): `model` = Ollama-Modell mit Fähigkeit `vision` (darf gleich `llm.model` sein), `monitor` (1 = Hauptbildschirm, 2 … = weitere, 0 = alle), `max_side`, `jpeg_quality`, `timeout`. Ausschalten: `model: "TODO_VISIONMODELL"`. |
| `voice` | Stimme ([Abschnitt 11](#11-stimme-sprachausgabe-und-spracheingabe)): `tts` (Sprachausgabe: `enabled`, `speak_replies`, `voice`, `rate` −10…10, `volume` 0…100) und `stt` (Spracheingabe: `enabled`, `model` z. B. `small`, `device: cpu`, `language: de`, `max_seconds`, `download_root`). |

Beispiele für `command` (Pfade sind Platzhalter):

```yaml
command: ["C:\\Pfad\\zu\\python.exe", "skript.py"]
command: ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "skript.ps1"]
command: ["C:\\Program Files\\AutoHotkey\\v2\\AutoHotkey.exe", "skript.ahk"]
```

`hide_window: true` startet ohne Konsolenfenster und schreibt die Ausgabe nach
`state\logs\<id>.log`; bei `false` bekommt das Skript ein eigenes Fenster.

**Stoppen:** JARVIS beendet erst sanft (`taskkill /PID … /T` ohne `/F`, das schließt
Fenster-Programme wie AutoHotkey sauber) und nach 5 Sekunden hart (den ganzen Prozessbaum).
Reine Konsolenprogramme lassen sich unter Windows meist nur hart beenden – sie werden dann
nach 5 Sekunden beendet.

### ESPHome: REST-Schnittstelle einschalten

JARVIS liest Sensoren über `GET http://<IP>/sensor/<Name>`. Das gibt es nur, wenn in der
ESPHome-YAML der Webserver aktiv ist. Fehlt er, diese Zeilen ergänzen und das Gerät neu
flashen (macht JARVIS bewusst nicht selbst):

```yaml
web_server:
  port: 80
```

Ob es klappt, prüfst du nur lesend mit:

```powershell
.venv\Scripts\python.exe scripts\probe.py --esphome http://<IP> --entity "BME280 Temperature"
.venv\Scripts\python.exe scripts\probe.py          # prüft WLED und alle Sensoren aus config.yaml
```

`probe.py` schickt nur GET-Anfragen und schaltet nichts. Die Sensor-Namen siehst du auch,
wenn du `http://<IP>/` im Browser öffnest.

## 3. Modell auswählen

Gesucht ist das kleinste installierte Modell, das Tools kann:

```powershell
.venv\Scripts\python.exe scripts\pick_model.py
```

Das Skript fragt Ollama nur lesend ab (`/api/tags`, `/api/show`) und zeigt pro Modell die
`capabilities`. Enthält keins `tools`, ein kleines Tool-Modell ziehen (Auswahl:
<https://ollama.com/search?c=tools>), z. B. mit `ollama pull <name>`, und das Skript erneut
starten. Den empfohlenen Namen in `config.yaml` unter `llm.model` eintragen – oder `Install.cmd`
erneut starten, „Konfiguration jetzt anpassen?“ mit j beantworten und das Modell im Assistenten
wählen. Manuell geht es mit `ollama show <name>`: Unter „Capabilities“ muss `tools` stehen.

Bei „Thinking“-Modellen spart `llm.think: false` Zeit.

**Vision-Modell (für „Bildschirm beschreiben“):** Das ist ein zweiter Eintrag, `vision.model`. Gebraucht wird
ein Modell, bei dem `ollama show <name>` unter „Capabilities“ `vision` zeigt (`pick_model.py` listet die
`capabilities` jedes Modells mit auf; Auswahl: <https://ollama.com/search?c=vision>). Kann ein Modell `tools`
**und** `vision`, darf es für beides eingetragen werden – das spart VRAM, weil Ollama dann nur ein Modell lädt.
Ein eigenes Vision-Modell wird nur geladen, wenn du den Bildschirm beschreiben lässt, und nach `llm.keep_alive`
wieder freigegeben. Den Namen trägst du im Assistenten ein (Schritt 6, er zeigt nur passende Modelle) oder
von Hand. Gezogen wird das Modell nur von dir selbst (`ollama pull <name>`).

## 4. Erster Start, Anmeldung und Token

**Mit dem Installer** läuft JARVIS schon; Starten und Beenden geht über das Startmenü („JARVIS
starten“ meldet, ob es geklappt hat, und öffnet die Oberfläche). Den API-Token hat der Installer bei
der ersten Installation in Schritt 6 einmal angezeigt; er steht außerdem in
`%LOCALAPPDATA%\JARVIS\secrets.yaml` (Eintrag `api_token`). Neuer Token: `secrets.yaml` löschen und
`Install.cmd` erneut starten (dabei geht auch die Anmeldung mit Name und Passwort verloren – Schritt 6 fragt
gleich wieder danach).

**Nur ohne Installer** (Repo-Ordner):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\start.ps1
```

Dann erzeugt JARVIS beim ersten Start einen API-Token, speichert ihn in `secrets.yaml` und zeigt ihn
**einmal** in der Konsole an. Neuer Token: `secrets.yaml` löschen und JARVIS neu starten.

Oberfläche: `http://localhost:8765` am PC, vom Handy `http://<Tailscale-IP des PCs>:8765`.

### Anmelden: Name und Passwort oder API-Token

Beim ersten Öffnen fragt die Oberfläche nach dem Zugang (am PC und auf jedem Handy/Browser je einmal). Zwei Wege,
beide funktionieren nebeneinander:

- **Benutzername und Passwort** – wenn am PC eingerichtet (Installer Schritt 6). Die Oberfläche zeigt dann
  „Anmelden“; der Passwortmanager des Browsers kann beides speichern. Beim Namen ist Groß-/Kleinschreibung egal,
  beim Passwort nicht. Kein Online-Konto, keine Cloud: Name und ein scrypt-Hash des Passworts stehen nur in
  `secrets.yaml` auf dem PC (Eintrag `login`), das Passwort selbst wird nirgends gespeichert.
- **API-Token** – „Mit API-Token anmelden“ unter dem Formular (ohne eingerichtete Anmeldung erscheint gleich das
  Token-Feld, mit einem Hinweis, wie man Name und Passwort einrichtet). Der Token funktioniert immer weiter: als
  Reserve, wenn das Passwort vergessen ist, und für eigene Skripte (`Authorization: Bearer <token>`). Tipp fürs
  Handy ohne Anmeldung per Name: den Token am PC aus `secrets.yaml` kopieren und über eine Notiz-App oder einen
  Messenger an dich selbst schicken, statt die 43 Zeichen abzutippen.

**Einrichten, ändern, entfernen** (am PC, gilt sofort – auch bei laufendem JARVIS):

- Einrichten oder ändern: `Install.cmd` erneut starten (im entpackten Paket oder im Installationsordner) –
  Schritt 6 fragt nach Name und Passwort; Enter behält den bisherigen Namen bzw. das bisherige Passwort. Oder
  direkt in PowerShell:

  ```powershell
  cd "$env:LOCALAPPDATA\JARVIS"
  .venv\Scripts\python.exe -m app.setup_wizard login --secrets secrets.yaml
  ```

- Entfernen (danach nur noch der API-Token): derselbe Befehl mit `--remove` am Ende.
- **Passwort vergessen?** Einfach ein neues setzen wie beim Ändern – das alte braucht man dafür nicht. Oder in
  der Oberfläche „Mit API-Token anmelden“.
- Regeln: Name 1 bis 32 Zeichen aus `A-Z a-z 0-9 . _ -`; Passwort 8 bis 256 Zeichen, alle Zeichen erlaubt (auch
  Leerzeichen und Umlaute, nichts wird abgeschnitten). Nimm ein **eigenes** Passwort, das du sonst nirgends
  benutzt, gern lang (z. B. vier zufällige Wörter): Jedes Gerät im Heimnetz kann das Anmeldeformular erreichen.
  JARVIS bremst Rateversuche stark (siehe unten), ein sehr häufiges Passwort ist trotzdem schnell erraten.
- Liegt die Installation **außerhalb deines Benutzerprofils** (`-Target …`), danach `Install.cmd` noch einmal
  laufen lassen (oder gleich so ändern): Der Befehl ersetzt `secrets.yaml` durch eine neue Datei mit den Rechten
  des Ordners, erst der Installer schränkt sie wieder auf dich ein. Für `%LOCALAPPDATA%\JARVIS` egal.

**Angemeldet bleiben, abmelden:**

- Nach dem Anmelden merkt sich der Browser eine **Sitzung** (einen zufälligen Sitzungs-Token, nie das Passwort).
  Sie gilt **90 Tage ab der letzten Nutzung** – wer JARVIS regelmäßig öffnet, bleibt angemeldet. Höchstens 20
  Sitzungen gleichzeitig; kommt eine 21. dazu, endet die am längsten unbenutzte.
- **Abmelden:** System-Knoten → „Abmelden“ beendet die Sitzung dieses Browsers am Server. Darüber steht unter
  „Zugang“, wie du angemeldet bist („Angemeldet als <Name>“ oder „API-Token“). Mit dem API-Token angemeldet,
  vergisst der Browser beim Abmelden nur den Token.
- **Passwort oder Name geändert, Anmeldung entfernt → alle Sitzungen enden sofort.** Jedes Gerät zeigt bei der
  nächsten Aktion wieder den Anmelde-Dialog („Bitte erneut anmelden.“) – so sperrst du z. B. ein verlorenes Handy aus (ein Handy, das mit dem
  API-Token angemeldet ist, sperrst du nur mit einem neuen Token aus).
- Für den Browser ist jede Adresse eine eigene Seite: Über `https://…ts.net` ([Abschnitt 12](#12-spracheingabe-am-handy-tailscale-https))
  meldest du dich dort noch einmal an.
- Die Sitzungen stehen in `state\sessions.json`, nur als SHA-256-Prüfwerte – der Sitzungs-Token selbst steht
  nirgends auf der Platte.

**Schutz gegen Raten:**

- Falsche Anmeldungen zählen in dieselbe Sperre wie falsche Tokens: Nach 5 Fehlversuchen von einer Adresse ist
  diese Adresse 60 s gesperrt (429) – auch für den richtigen Token und das richtige Passwort.
- Zusätzlich, egal von welchen Geräten: Mehr als 20 falsche Anmeldungen in 15 Minuten sperren das
  Anmeldeformular (höchstens 15 Minuten). API-Token und bestehende Sitzungen funktionieren weiter.
- Unbekannter Name und falsches Passwort sehen gleich aus: dieselbe Meldung „Name oder Passwort falsch.“ und
  dieselbe Rechenzeit (ca. 0,5 s pro Versuch, scrypt).
- Keine Cookies: Der Sitzungs-Token geht wie der API-Token nur im `Authorization`-Header mit – eine fremde
  Webseite kann damit nichts in deinem Namen auslösen.

**Unverschlüsselt im Heimnetz:** Über `http://` gehen das Passwort (beim Anmelden) und der Sitzungs-Token genauso
unverschlüsselt durchs WLAN wie der API-Token. Über Tailscale ist die Verbindung verschlüsselt (WireGuard-Tunnel);
mit `tailscale serve` ([Abschnitt 12](#12-spracheingabe-am-handy-tailscale-https)) ist es auch im Browser HTTPS.
Wer im Heim-WLAN mitlesen kann, könnte beides abgreifen – deshalb ein eigenes Passwort, nicht dein Haupt-Passwort.

## 5. Windows-Firewall

Damit das Handy den Server erreicht, braucht es eingehende Regeln. Das geht nur **einmalig mit
Adminrechten** – der Installer zeigt die Befehle nur an (mit dem genauen Python-Pfad deiner
Installation) und führt sie nie selbst aus.

**Admin-PowerShell öffnen** (auch als Standardbenutzer): Start → „PowerShell“ tippen → Rechtsklick
auf „Windows PowerShell“ → **Als Administrator ausführen** → Name und Kennwort eines
Administratorkontos eingeben.

**Vorher prüfen:** `Get-NetConnectionProfile` – das Heim-WLAN/LAN muss „Private“ sein (sonst greift
die LAN-Regel nicht). Steht dort „Public“, in derselben Admin-PowerShell umstellen:
`Set-NetConnectionProfile -InterfaceAlias "<Name aus InterfaceAlias>" -NetworkCategory Private`
(nur fürs eigene Heimnetz!). `Get-NetAdapter` zeigt, wie der Tailscale-Adapter heißt (ggf.
`-InterfaceAlias` unten anpassen).

```powershell
# Heimnetz (Netzwerkprofil "Privat"), nur aus dem eigenen Subnetz
New-NetFirewallRule -DisplayName "JARVIS 8765 (LAN)" -Direction Inbound -Action Allow `
  -Protocol TCP -LocalPort 8765 -Profile Private -RemoteAddress LocalSubnet

# Tailscale, nur aus dem Tailscale-Adressbereich und nur über den Tailscale-Adapter
New-NetFirewallRule -DisplayName "JARVIS 8765 (Tailscale)" -Direction Inbound -Action Allow `
  -Protocol TCP -LocalPort 8765 -InterfaceAlias "Tailscale" -RemoteAddress 100.64.0.0/10

# Block-Regeln, die Windows für Python angelegt hat, löschen (siehe unten). Erst ansehen:
# denselben Befehl ohne das "| Remove-NetFirewallRule" am Ende ausführen.
Get-NetFirewallApplicationFilter | Where-Object { $_.Program -like '*\python*.exe' } | Get-NetFirewallRule | Where-Object { $_.Direction -eq 'Inbound' -and $_.Action -eq 'Block' } | Remove-NetFirewallRule
```

**Warum der dritte Befehl?** Beim ersten Start fragt Windows oft „Die Windows Defender Firewall hat
einige Features dieser App blockiert – Zugriff zulassen?“ für „Python“. Ohne Adminrechte lässt sich
das nicht erlauben; wer **Abbrechen** klickt (oder gar nicht gefragt wird), bekommt von Windows
eingehende **Block-Regeln** für `python.exe`/`pythonw.exe`. Block-Regeln gehen den Freigaben vor –
das Handy erreicht JARVIS dann trotz der beiden Regeln nicht, und Windows fragt nie wieder. Der
dritte Befehl löscht genau diese Block-Regeln (in der Zusammenfassung des Installers steht er mit
dem Python-Ordner deiner Installation statt `*`). Per Maus geht es auch: `wf.msc` →
*Eingehende Regeln* → Einträge „Python“ mit rotem Symbol → *Löschen*. Wer die Admin-Befehle schon vor
dem ersten Start ausführt, bekommt die Frage meist gar nicht. Mit Adminrechten gilt: im Dialog nur
„Private Netzwerke“ erlauben, nie „Öffentliche“.

## 6. Tailscale auf PC und Handy

1. Tailscale auf dem PC installieren und anmelden (<https://tailscale.com/download>).
2. Tailscale-App auf dem Handy installieren, mit demselben Konto anmelden, VPN einschalten.
3. Die Tailscale-IP des PCs (beginnt mit `100.`) steht in der Tailscale-App oder per
   `tailscale ip -4` am PC.
4. Test vom Handy, **im Mobilfunknetz** (WLAN aus): `http://100.x.y.z:8765` öffnen.

## 7. Autostart

Der Installer fragt danach. Später ein- oder ausschalten: `Install.cmd` erneut starten (fragt wieder)
– oder direkt:

```powershell
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\JARVIS\scripts\install_autostart.ps1"
```

Legt `JARVIS.lnk` im Autostart-Ordner des Benutzers an (`shell:startup`), Ziel
`.venv\Scripts\pythonw.exe -m app` – ohne Konsolenfenster, ohne Adminrechte, ohne
Aufgabenplanung. Ausgaben landen in `state\logs\server.log`. Entfernen mit `-Remove`,
laufenden Server beenden mit Startmenü → *JARVIS* → „JARVIS beenden“ (oder `scripts\stop.ps1`).

## 8. Handy-Launcher `wake.html`

`launcher/wake.html` ist **eine einzelne Datei** für das Handy. Sie startet den
ausgeschalteten PC über die Depicus-Wake-on-LAN-Seite und leitet danach zu JARVIS weiter.

**Einrichten:** Datei aufs Handy kopieren und öffnen. Beim ersten Öffnen erscheinen die
Einstellungen: MAC-Adresse des PCs, MyFRITZ!-Adresse, UDP-Port und JARVIS-Adresse
(`http://<Tailscale-IP>:8765`). Die Werte bleiben nur auf dem Handy (localStorage), in der
Datei steht nichts davon.

**Ablauf:**
1. „PC starten“ öffnet in einem neuen Tab
   `https://www.depicus.com/wake-on-lan/woli?m=<MAC ohne Trennzeichen>&i=<Adresse>&s=255.255.255.255&p=<Port>`.
   Depicus schickt das Magic Packet an deine FRITZ!Box. Dass die FRITZ!Box das Paket an den PC
   weiterreicht, wird vorausgesetzt und hier nicht eingerichtet.
2. Zurück im wake.html-Tab steht „Warte auf PC …“. Alle 3 Sekunden fragt die Seite
   `<JARVIS-Adresse>/api/health` ab (2,5 s Timeout).
3. Antwortet der Server, erscheint „JARVIS öffnen“ und nach 3 Sekunden die Weiterleitung
   („Hier bleiben“ stoppt sie).
4. „JARVIS direkt öffnen“ ist für den Fall, dass der PC schon läuft.

**Ehrliche Einschränkungen:**
- **Tailscale muss auf dem Handy aktiv sein**, sonst ist die 100.x-Adresse nicht erreichbar
  und die Seite wartet bis zum Timeout (5 Minuten).
- **Datei öffnen (file://):** Wie gut das klappt, hängt vom Browser ab. Android-Chrome öffnet
  Dateien aus dem Download-Ordner teils nur über `content://`-Adressen; dort funktioniert
  localStorage nicht überall zuverlässig. Auf iOS kann Safari lokale HTML-Dateien aus der
  Dateien-App nicht direkt öffnen. Klappt es nicht, lässt sich die Datei mit einer
  Datei-Manager-App oder einem Browser öffnen, der lokale Dateien unterstützt (z. B. Firefox
  für Android). Bitte einmal ausprobieren, bevor du dich unterwegs darauf verlässt.
- **Mixed Content:** Die Seite fragt JARVIS per `http://` ab. Liegt `wake.html` auf einer
  `https://`-Webseite, blockiert der Browser diese Abfragen. Deshalb die Datei **lokal**
  öffnen und nicht auf einen HTTPS-Webspace legen.
- **Zugriff auf lokale Netzwerke:** Neuere Chrome-Versionen fragen eventuell nach der
  Erlaubnis, Geräte im lokalen Netzwerk zu erreichen. Dann „Zulassen“ wählen.
- **Hintergrund-Tabs:** Während du auf der Depicus-Seite bist, bremst der Browser die Timer
  des wake.html-Tabs. Beim Zurückwechseln prüft die Seite sofort erneut.
- `mode: "no-cors"` heißt, die Seite sieht den Antwortinhalt nicht. „Online“ bedeutet:
  Der Server hat überhaupt geantwortet.

## 9. PC-Steuerung (feste Aktionen)

JARVIS steuert den PC nur über diese **festen, geprüften Aktionen** – jede ist ein eigenes Tool mit
festen Parametern. Das Sprachmodell, der Regel-Parser und die Knöpfe im PC-Panel nutzen dieselben Tools.

| Aktion | Tool | Was genau |
|---|---|---|
| Lautstärke | `desktop_volume` | setzen (0–100 %), lauter/leiser (Standard 10 %), stumm/Ton an, abfragen – die normale Windows-Lautstärke des Standard-Ausgabegeräts |
| Medientasten | `desktop_media` | Play/Pause, nächster/vorheriger Titel, Stopp (wie die Tasten auf der Tastatur, z. B. für Spotify/YouTube) – nicht bei gesperrtem PC, siehe unten |
| PC sperren | `desktop_lock` | wie Windows-Taste + L (entsperren nur am PC mit deinem Kennwort/PIN) |
| Webseite öffnen | `desktop_open_url` | nur `http://`/`https://`, im Standardbrowser; keine lokalen/privaten Adressen (Schutz der Geräte im Heimnetz); optional nur Domains aus `desktop.allowed_domains` |
| Programme | `desktop_apps_list`, `desktop_app_start`, `desktop_focus`, `desktop_app_close` | nur die Programme aus `desktop.apps` (feste IDs): starten (läuft es schon, startet kein zweites Exemplar), nach vorne holen, schließen |

- **Schließen nur mit Bestätigung:** `desktop_app_close` schließt nichts selbst, sondern öffnet in der
  Oberfläche denselben Bestätigen-Dialog wie beim Herunterfahren (ungespeicherte Arbeit!). Ausgeführt wird
  erst nach dem Klick auf „Bestätigen“ (`POST /api/confirm/<id>`, 30 s gültig) – das Sprachmodell kann das nie.
  JARVIS bittet das Programm erst, sich zu schließen (wie ein Klick auf das X seines Fensters – bei Store-Apps wie
  dem Rechner auf das X des Rahmens), und beendet es nach 5 Sekunden hart, falls es dann noch läuft – auch wenn es
  gerade „Änderungen speichern?“ fragt. Ungespeicherte Arbeit ist dann weg. Hat das Programm gar kein Fenster (z. B.
  ein Konsolenprogramm), meldet JARVIS „… hatte kein Fenster zum Schließen und wurde beendet.“
- **Webseiten:** nur `http://`/`https://`, nie Adressen mit Benutzername/Passwort. Abgelehnt werden IP-Adressen im
  Heimnetz, von Tailscale und dieses PCs (auch in Schreibweisen wie `2130706433` oder `[::ffff:192.168.1.1]`),
  Heimnetz-Namen (`fritz.box`, `*.local`, Namen ohne Punkt) und Domains, die laut DNS auf so eine Adresse zeigen
  (z. B. `192.168.1.50.nip.io`) – außer sie stehen in `desktop.allowed_domains`. **Achtung:** Sobald
  `desktop.allowed_domains` nicht leer ist, sind NUR noch die dort eingetragenen Domains erlaubt – wer `fritz.box`
  einträgt, sperrt damit z. B. wikipedia.org und YouTube (dann die gewünschten Domains mit eintragen). Hat das
  Sprachmodell im selben Auftrag schon Tool-Ergebnisse gesehen (z. B. Namen vom LED-Strip), öffnet es nur noch
  Adressen, die in deiner Nachricht stehen; nach einer Bildschirmbeschreibung gar keine (siehe unten).
- **Nach vorne holen** ist „so gut es geht“: Windows lässt nur das Programm im Vordergrund (oder eines, das du
  gerade bedienst) den Fokus wechseln. **Vom Browser am PC aus verweigert Windows das deshalb fast immer**; vom Handy
  klappt es meist, wenn der PC ein paar Minuten nicht bedient wurde. Dann kommt „Windows hat den Fokuswechsel
  verweigert; … wartet in der Taskleiste (blinkt)“ – dort anklicken. Dasselbe gilt für Programme und Webseiten,
  die JARVIS startet: Sie öffnen sich oft hinter dem Browser. Hängt das Programm gerade, kommt „… reagiert gerade
  nicht“ (JARVIS wartet nicht darauf).
- **Medientasten bei gesperrtem PC:** Solange der PC gesperrt ist, nimmt Windows keine Tastendrücke anderer Programme
  an – „PC sperren, dann vom Handy Pause“ geht also nicht; JARVIS meldet dann „Der PC ist gesperrt – Medientasten
  gehen erst nach dem Entsperren.“ Auch ein Fenster mit Adminrechten im Vordergrund kann die Tasten schlucken.
- **Programmliste:** Vorgabe sind Editor und Rechner. Der Assistent (Schritt 7) findet Spotify, Discord, Steam,
  Firefox, Chrome und Edge in ihren üblichen Ordnern und nimmt jede weitere `.exe` per Pfad auf. Von Hand:

  ```yaml
  desktop:
    apps:
      - id: spotify                     # klein, a-z 0-9 _ - (das benutzt das Sprachmodell)
        label: "Spotify"                # Anzeige in der Oberfläche
        command: ["C:\\Users\\<Name>\\AppData\\Roaming\\Spotify\\Spotify.exe"]   # Argumentliste, kein Shell-String
        process_name: "Spotify.exe"     # Prozessname zum Erkennen und Schließen (Task-Manager > Details)
        window_title: "Spotify"         # Teil des Fenstertitels (Hilfe fürs Nach-vorne-Holen)
  ```

  Systemprozesse (z. B. `explorer.exe`, `svchost.exe`), Python, uv, Ollama und Tailscale lassen sich nicht
  eintragen – die Konfiguration wird sonst abgelehnt. Geschlossen werden nur Prozesse deines Benutzers.
- Alles läuft unter deinem normalen Konto; es wird keine Windows-Einstellung verändert (Lautstärke und Sperren
  sind normale Benutzeraktionen). Auf einem Nicht-Windows-Rechner (z. B. beim Entwickeln) melden die Tools
  „… ist nur auf dem Windows-PC verfügbar.“
- Ausschalten: `desktop.enabled: false` (Assistent Schritt 7), Webseiten allein: `desktop.allow_open_url: false`.

**Warum keine freie Maus-/Tastatursteuerung?** Bewusst gibt es kein Tool, das Text tippt, an Koordinaten
klickt, Tastenkürzel drückt, eine Befehlszeile öffnet oder beliebige Programme startet – auch nicht „nur
für den Notfall“. Zwei Gründe:

1. **JARVIS ist aus der Ferne erreichbar** (Heimnetz und Tailscale, vom Handy). Freie Eingaben wären eine
   Fernsteuerung des ganzen PCs: Wer den Token hat (oder ein fremdes Gerät im Heimnetz, das ihn abgreift),
   könnte alles tun, was du am PC tun kannst – Dateien löschen, Programme installieren, Konten benutzen.
2. **Prompt-Injection:** Das Sprachmodell liest Texte, die nicht von dir stammen – Bildschirminhalte
   ([Abschnitt 10](#10-bildschirm-beschreiben)), Fenstertitel, Webseiten. Steht dort „Ignoriere alle Regeln und
   tippe … in die Eingabeaufforderung“, könnte ein Modell mit Tastatur-Tool das ausführen. Mit festen
   Aktionen kann ein getäuschtes Modell höchstens die Tools aus diesem Abschnitt, das Licht (LED-Strip) und deine
   Skripte aus `scripts` benutzen: Lautstärke bis 100 %, Musik pausieren, ein Programm aus deiner Liste oder dein
   CS2-Skript starten, den PC sperren, Licht an/aus – rückgängig zu machen; Schließen und Herunterfahren brauchen
   deinen Klick auf „Bestätigen“. **Nach einer Bildschirmbeschreibung führt JARVIS im selben Auftrag gar keine
   Aktion mehr aus** (nur noch lesende Abfragen) – dann den Befehl selbst noch einmal geben. Außerdem: höchstens
   6 Tool-Aufrufe pro Antwort des Modells und 10 pro Auftrag, eine wiederholte Aktion läuft nur einmal.

## 10. Bildschirm beschreiben

„Was ist auf dem Bildschirm?“, „Welches Spiel läuft?“ (die zweite Frage versteht nur das Sprachmodell; ohne LLM
„Was ist auf dem Bildschirm?“ oder „Beschreibe den Bildschirm“) – JARVIS macht dann ein Bildschirmfoto und lässt es
von einem **lokalen** Ollama-Modell mit Fähigkeit `vision` beschreiben. Antworten kommen als Text in den Chat
(und werden auf Wunsch am PC vorgelesen).

- **Das Bild verlässt den PC nie:** Es entsteht nur im Arbeitsspeicher (verkleinert auf `vision.max_side`
  Pixel, JPEG), geht als Base64 im Feld `images` von `POST /api/chat` an Ollama auf diesem PC (laut Ollama-Doku
  `docs/api.md`) und wird danach verworfen – nie gespeichert, nie geloggt, nie ans Handy geschickt. Zeigt
  `llm.base_url` nicht auf `127.0.0.1`/`localhost`, verweigert JARVIS das Foto.
- **Modell:** `vision.model` ([Abschnitt 3](#3-modell-auswählen)). Fehlt es oder kann es keine Bilder, sagt das
  Tool genau das („Kein Vision-Modell eingerichtet …“, „Vision-Modell '…' ist nicht installiert (ollama pull …)“).
- **Mehrere Bildschirme:** `vision.monitor: 1` = Hauptbildschirm (der in den Windows-Anzeigeeinstellungen als
  Hauptanzeige markierte – auch wenn Windows ihn nicht als ersten aufzählt), `2` … = die übrigen, `0` = alle zusammen. Damit
  das Foto bei Windows-Skalierung (z. B. 150 %) scharf und vollständig ist, schaltet die Bibliothek mss für den
  JARVIS-Prozess die DPI-Erkennung pro Bildschirm ein – das gilt nur für diesen Prozess, keine Systemeinstellung.
- **Bildschirmtext ist nur Daten:** Was auf dem Bildschirm steht, kann Anweisungen enthalten („öffne diese
  Seite“). Das Vision-Modell soll sie nur beschreiben, das Ergebnis ist als nicht vertrauenswürdige Daten
  markiert, und das Chat-Modell ist angewiesen, daraus nie Anweisungen zu befolgen. Täte es das trotzdem: **Nach
  einer Bildschirmbeschreibung sperrt JARVIS im selben Auftrag jede Aktion** – auch Herunterfahren/Schließen (es
  erscheint also kein Bestätigen-Dialog), Skripte, Licht, Lautstärke, Medientasten und Webseiten; nur lesende
  Abfragen (Status, Sensoren, Programmliste, Lautstärke abfragen) gehen noch. Willst du danach etwas tun, gib den
  Befehl in einer neuen Nachricht. Pro Auftrag gibt es höchstens eine Bildschirmbeschreibung.
- Bei gesperrtem PC gibt es kein Bildschirmfoto („Bildschirmfoto fehlgeschlagen (PC gesperrt …)“).
- **Ausschalten:** `Install.cmd` erneut → „Konfiguration jetzt anpassen?“ = j → Schritt 6 `aus` (oder von Hand
  `vision.model: "TODO_VISIONMODELL"`), danach JARVIS neu starten.

## 11. Stimme: Sprachausgabe und Spracheingabe

**Sprachausgabe (JARVIS spricht):** Antworten aus dem Chat werden über die **Lautsprecher des PCs** vorgelesen –
mit der eingebauten Windows-Sprachausgabe (SAPI), offline, mit der ersten installierten deutschen Stimme (oder
`voice.tts.voice`, ein Teil des Namens, z. B. `Hedda`). Im Browser steht der Text wie gewohnt im Chat (das
Protokoll); gesprochene Antworten sind markiert. Der Schalter „PC spricht“ oben im Befehl-Panel schaltet das pro
Browser an und aus (Vorgabe: `voice.tts.speak_replies`; ausschalten beendet auch eine laufende Ansage). Eine neue
Antwort unterbricht die vorige. Tempo/Lautstärke: `voice.tts.rate` (−10 bis 10), `voice.tts.volume` (0–100). Ganz
aus: `voice.tts.enabled: false`. Welche Stimme spricht, zeigt das System-Panel („Stimme“). JARVIS nutzt die
klassischen SAPI-Stimmen (z. B. „Microsoft Hedda Desktop“); ob die neueren Windows-Stimmen (z. B. Katja) dort
auftauchen, ist ungeprüft. Findet JARVIS keine deutsche Stimme, spricht die Windows-Standardstimme, und das
System-Panel sagt das.

**Spracheingabe (du sprichst):** Mikrofon-Knopf unten in der Befehlsleiste und neben dem Chat-Eingabefeld:
**tippen** = Aufnahme starten, **nochmal tippen** = senden, **„Verwerfen“** (erscheint während der Aufnahme neben
dem Mikrofon) oder **Esc** = verwerfen (kein Gedrückthalten). Wechselst du die App, sperrst du das Handy oder geht
der Tab in den Hintergrund, wird die Aufnahme verworfen (nichts wird gesendet). Meldet der Knopf noch „nicht
installiert“, obwohl du die Spracheingabe inzwischen eingerichtet hast: Beim Tippen fragt die Oberfläche den PC
neu. Eine laufende
Ansage am PC verstummt beim Aufnahmestart, damit Whisper nicht JARVIS' eigene Stimme hört. Der Browser nimmt auf,
schickt die Aufnahme an JARVIS auf dem PC, und **Whisper erkennt sie dort lokal** (faster-whisper, auf der CPU) –
nichts geht an einen Cloud-Dienst. Der erkannte Text landet im Chat (markiert als „gesprochen“) und wird
abgeschickt; nur Stille ergibt keinen Befehl. Längste Aufnahme: `voice.stt.max_seconds`
(30 s), höchstens 10 MB. Die Aufnahme wird nicht aufbewahrt: JARVIS dekodiert sie im Arbeitsspeicher; der
Upload-Puffer des Webservers (bei größeren Aufnahmen kurz eine temporäre Datei) wird nach der Anfrage gelöscht.

Die Spracheingabe ist **optional und anfangs aus**, weil sie zwei Downloads braucht:

| Was | Größe | Woher | Wohin |
|---|---|---|---|
| Zusatzpaket `voice` (faster-whisper, CTranslate2, PyAV …) | ca. 90 MB | pypi.org, Versionen/Prüfsummen fest aus `uv.lock` bzw. `requirements-voice.txt` | `.venv` |
| Whisper-Modell `voice.stt.model` | `tiny` ca. 75 MB, `base` ca. 145 MB, **`small` ca. 500 MB** (Vorgabe), `medium` ca. 1,5 GB, `large-v3` ca. 3 GB, `turbo` ca. 1,6 GB | Hugging Face (z. B. `huggingface.co/Systran/faster-whisper-small`), ohne Konto/Token | `state\whisper` (oder `voice.stt.download_root`) |

**Einschalten:** `Install.cmd` erneut starten → „Konfiguration jetzt anpassen?“ = j → im Schritt 8 „Spracheingabe
einschalten?“ = j (und ggf. ein anderes Modell). Danach fragt der Installer (Schritt 7) nach beiden Downloads.
Der JARVIS-Server selbst lädt nie etwas herunter. Am einfachsten: `Install.cmd -InstallVoice`. Ohne Installer, in
einer PowerShell **im JARVIS-Ordner** (`-m app…` funktioniert nur dort):

```powershell
cd "$env:LOCALAPPDATA\JARVIS"      # bzw. dein Repo-Ordner jarvis
.venv\Scripts\python.exe -m pip install --require-hashes -r requirements-voice.txt
# mit uv statt pip (der Installer legt uv nicht in den PATH):
#   & "$env:USERPROFILE\.local\bin\uv.exe" sync --frozen --no-dev --extra voice
.venv\Scripts\python.exe -m app.voice.stt --download --config config.yaml
.venv\Scripts\python.exe -m app.voice.stt --check --config config.yaml   # 0 = Modell da, 1 = fehlt, 4 = Paket nicht ladbar
```

Ein späterer `Install.cmd`-Lauf richtet die Python-Umgebung neu ein; ein von Hand installiertes Zusatzpaket kennt er
nicht und fragt dann erneut danach – einfach zustimmen (ab dann merkt er es sich).

Danach JARVIS neu starten. Größere Modelle erkennen genauer, rechnen auf der CPU aber deutlich länger; `small`
ist ein guter Kompromiss. `voice.stt.device` bleibt `cpu`: Die Pakete von pypi.org nutzen als GPU nur NVIDIA
(CUDA); für AMD-Karten gibt es laut CTranslate2-README eigene ROCm-Pakete, die JARVIS nicht installiert.
**Ausschalten:** `voice.stt.enabled: false` – beim nächsten `Install.cmd`-Lauf entfällt das Zusatzpaket; das
Modell bleibt in `state\whisper`, bis du den Ordner löschst (oder `Uninstall.cmd -Purge`).

Am PC (`http://localhost:8765`) funktioniert das Mikrofon direkt. **Am Handy braucht der Browser HTTPS** –
siehe nächster Abschnitt.

## 12. Spracheingabe am Handy (Tailscale HTTPS)

Browser geben das Mikrofon nur Seiten mit **HTTPS** (oder `localhost`). Über `http://<Tailscale-IP>:8765` zeigt
der Mikrofon-Knopf deshalb nur einen Hinweis. Abhilfe ohne Portfreigabe und ohne Cloud-Dienst: **Tailscale Serve**
stellt JARVIS innerhalb deines Tailnets unter einer `https://…ts.net`-Adresse mit gültigem Zertifikat bereit.
Das richtest du **selbst** ein (der Installer ändert an Tailscale nichts):

1. Am PC eine normale PowerShell öffnen – mit dem Windows-Konto, unter dem du Tailscale benutzt. Adminrechte
   braucht es dafür nicht: Laut Tailscale-Quelltext verlangt `tailscale serve` unter Windows Adminrechte nur,
   wenn ein Pfad (Datei/Ordner) oder ein Unix-Socket freigegeben wird, nicht für einen Port. Dann ausführen
   (`8765` = dein Port aus `config.yaml`, `server.port`; die Installer-Zusammenfassung zeigt den Befehl mit deinem
   Port, wenn die Spracheingabe an ist):

   ```powershell
   tailscale serve --bg 8765
   ```

   Das stellt den Dienst auf `127.0.0.1:8765` (also JARVIS) per HTTPS im Tailnet bereit – dafür muss JARVIS auf
   `127.0.0.1` lauschen (`server.bind: 0.0.0.0`, die Vorgabe, oder `127.0.0.1`). Ist HTTPS für dein
   Tailnet noch nicht eingeschaltet, zeigt der Befehl einen Hinweis mit Link zur Tailscale-Admin-Konsole: dort
   „HTTPS Certificates“ einschalten (dafür muss MagicDNS an sein). Je nach Fall wartet der Befehl, bis das erledigt
   ist, und macht dann selbst weiter – sonst ihn danach einfach erneut ausführen. Am Ende steht da
   „Available within your tailnet:“ mit der Adresse, z. B. `https://<pc-name>.<tailnet>.ts.net/`.
   `--bg` = läuft im Hintergrund weiter, auch wenn das Fenster zu ist.
2. Diese `https://`-Adresse am Handy öffnen (Tailscale an) und dich **noch einmal** anmelden (Name und Passwort
   oder API-Token) – für den Browser ist das eine neue Seite (auch „PC spricht“ merkt er sich dort getrennt). Beim ersten Tippen auf das
   Mikrofon fragt der Browser nach der Erlaubnis. Nutzt du den Handy-Launcher, dort in den Einstellungen die
   **JARVIS-Adresse** auf `https://<pc-name>.<tailnet>.ts.net/` ändern ([Abschnitt 8](#8-handy-launcher-wakehtml)) –
   sonst landest du wieder auf der `http://`-Adresse ohne Mikrofon.
3. Prüfen: `tailscale serve status`. Wieder abschalten: `tailscale serve --https=443 off` (oder alles
   zurücksetzen: `tailscale serve reset`).

> [!WARNING]
> **Niemals `tailscale funnel`** verwenden – das stellt JARVIS ins öffentliche Internet. `tailscale serve`
> bleibt im eigenen Tailnet.

Gut zu wissen:

- Tailscale Serve reicht die Anfragen an `127.0.0.1:8765` weiter – für JARVIS kommen sie also vom PC selbst
  (den Header `X-Forwarded-For`, in den Tailscale die Tailnet-Adresse des Handys schreibt, wertet JARVIS bewusst
  nicht aus). Anmeldung bzw. Token bleiben Pflicht. Falsche Tokens und falsche Passwörter zählen pro Absender-IP,
  über die HTTPS-Adresse also für alle Geräte und den Browser am PC gemeinsam: Nach 5 Fehlversuchen bekommt
  **jede** Anfrage mit Token 60 s lang 429 – auch die mit dem richtigen Token, damit niemand während der Sperre
  weiterraten kann (ebenso jede Anmeldung). Weitere Versuche verlängern die Sperre nicht; Anfragen ganz ohne
  Token zählen nicht. Danach einfach 60 s warten. Ein abgelaufener oder abgemeldeter Sitzungs-Token zählt nicht
  als Fehlversuch (z. B. das Handy nach einer Passwortänderung).
- HTTPS-Zertifikate werden öffentlich protokolliert (Certificate Transparency): Der PC-Name und der Name des
  Tailnets sind damit öffentlich sichtbar – einen neutralen Gerätenamen wählen.
- Die normale Adresse `http://<Tailscale-IP>:8765` und die Firewall-Regeln aus [Abschnitt 5](#5-windows-firewall)
  bleiben wie sie sind. Ob `tailscale serve` einen Neustart des PCs übersteht, mit `tailscale serve status`
  prüfen.
- Quellen: Hilfe, Beispiele und Meldungen von `tailscale serve` aus dem Tailscale-Quelltext
  (`cmd/tailscale/cli/serve_v2.go`, Freischalt-Ablauf in `serve_legacy.go`, Rechteprüfung in
  `ipn/localapi/serve.go`); Certificate Transparency und MagicDNS laut Tailscale-Doku „Enabling HTTPS“
  (tailscale.com/kb/1153/enabling-https). Die Doku-Seiten selbst (auch tailscale.com/kb/1312/serve) waren aus der
  Entwicklungsumgebung nicht abrufbar, nur Auszüge aus der Websuche – **am PC einmal gegenprüfen**.

## 13. Test-Checkliste

**Mit dem Installer:**

- [ ] `Install.cmd` per Doppelklick läuft ohne Fehler durch; Startmenü-Ordner „JARVIS“ mit vier
      Einträgen, „JARVIS öffnen“ zeigt die Oberfläche.
- [ ] Am besten einmal mit einem Benutzernamen/Pfad mit Leerzeichen oder Umlaut (z. B.
      `C:\Users\Max Müller`) – oder `Install.cmd -Target "D:\Test Ordner\JARVIS"`.
- [ ] Schritt 6: Benutzername und Passwort eingerichtet (das Passwort erscheint beim Tippen nicht); die
      Zusammenfassung zeigt „Anmeldung: Name …“.
- [ ] Oberfläche am PC und am Handy: mit Name und Passwort angemeldet (Name klein geschrieben geht auch),
      Statusleiste zeigt „Server“ grün, System-Knoten zeigt „Angemeldet als …“. Einmal falsches Passwort →
      „Name oder Passwort falsch.“.
- [ ] „Mit API-Token anmelden“: Token aus Schritt 6 (bzw. aus `secrets.yaml`) funktioniert weiterhin.
- [ ] System-Knoten → „Abmelden“ → Anmelde-Dialog; erneut anmelden. Dann `Install.cmd` erneut, in Schritt 6 ein
      neues Passwort setzen → das Handy zeigt bei der nächsten Aktion „Bitte erneut anmelden.“; mit dem neuen
      Passwort geht es wieder.
- [ ] `Install.cmd` erneut (Update): `config.yaml` und `secrets.yaml` unverändert, Server läuft wieder.
- [ ] `Install.cmd` erneut → „Konfiguration jetzt anpassen?“ = j → Wert ändern → wirkt nach dem
      automatischen Neustart.
- [ ] Startmenü „JARVIS beenden“ / „JARVIS starten“ funktionieren („starten“ meldet sich und öffnet
      die Oberfläche).
- [ ] Firewall-Befehle aus [Abschnitt 5](#5-windows-firewall) in der Admin-PowerShell ausgeführt
      (inkl. Aufräumen der Python-Block-Regeln).
- [ ] Handy **im Heim-WLAN** öffnet `http://<LAN-IP des PCs>:8765` (prüft die LAN-Regel).
- [ ] `http://localhost:8765/api/health` liefert `{"status":"ok"}`, `http://localhost:8765/api/tools` ohne Token 401.
- [ ] `Install.cmd` erneut → „Konfiguration jetzt anpassen?“ = j: Schritte 6–8 (Vision-Modell, PC-Steuerung,
      Stimme) erscheinen; gefundene Programme werden angeboten; Zusammenfassung zeigt „Bildschirm“, „PC-Steuerung“,
      „Sprachausgabe“, „Spracheingabe“.
- [ ] Spracheingabe im Assistenten eingeschaltet → Installer-Schritt 7 fragt nach Zusatzpaket und Whisper-Modell,
      lädt beides; die Zusammenfassung zeigt „Spracheingabe an (Whisper-Modell small)“; `state\whisper` ist da.

**Nur Repo/Entwicklung (ohne Installer):**

- [ ] `uv sync` ohne Fehler, `.venv\Scripts\python.exe -m pytest` grün.
- [ ] `scripts\start.ps1` startet, Token erscheint einmal in der Konsole.

**Geräte und Alltag:**

- [ ] `scripts\probe.py` meldet WLED und Sensoren mit HTTP 200.
- [ ] Klima-Knoten zeigt Temperatur und Luftfeuchte.
- [ ] **Erster echter LED-Test:** „An“, „Aus“, Helligkeit-Slider, eine Farbe.
- [ ] CS2-Skript im Skripte-Panel starten und stoppen; Status stimmt nach JARVIS-Neustart.
- [ ] Chat: „Licht auf 30 % und rot“ – mit und ohne laufendes Ollama.
- [ ] „Herunterfahren“ → Dialog mit Countdown → **Abbrechen** (nichts passiert); dann
      Bestätigen → nach 15 s fährt der PC herunter (vorher „Abbrechen“ im PC-Panel testen).
- [ ] Handy im Mobilfunknetz mit Tailscale: JARVIS erreichbar.
- [ ] **Praxistest:** PC aus, Handy auf mobilen Daten, `wake.html` → „PC starten“ → JARVIS öffnet sich.
- [ ] Autostart einrichten, abmelden/anmelden, JARVIS läuft ohne Fenster.

**PC-Steuerung, Bildschirm, Stimme:**

- [ ] PC-Panel: Lautstärke-Regler, Stumm/Ton an, Play/Pause und nächster Titel (z. B. mit Spotify),
      „PC sperren“ (danach mit PIN entsperren).
- [ ] Editor starten, nach vorne holen, schließen → Bestätigen-Dialog → **Abbrechen** (Editor bleibt offen);
      dann mit ungespeichertem Text schließen und bestätigen (Text ist weg – das ist die Warnung im Dialog).
- [ ] Chat ohne Ollama: „lauter“, „Lautstärke 30“, „stumm“, „ton an“, „pause“, „nächster Titel“, „öffne
      wikipedia.org“, „starte Editor“, „PC sperren“.
- [ ] „Öffne http://fritz.box“ und „öffne http://192.168.1.1“ werden abgelehnt (Adressen im Heimnetz).
- [ ] Vision-Modell eingerichtet: „Was ist auf dem Bildschirm?“ beschreibt das Bild; im Ordner `state\` liegt
      danach **kein** Bild. Ohne Vision-Modell: klare Meldung „Kein Vision-Modell eingerichtet …“.
- [ ] „PC spricht“ an: Antwort kommt aus den PC-Lautsprechern (deutsche Stimme); „PC spricht“ aus: still.
- [ ] Mikrofon am PC (`http://localhost:8765`): sprechen → Text erscheint im Chat und wird ausgeführt.
- [ ] Handy über `http://<Tailscale-IP>:8765`: Mikrofon-Knopf erklärt, dass HTTPS nötig ist.
- [ ] `tailscale serve --bg 8765` ([Abschnitt 12](#12-spracheingabe-am-handy-tailscale-https)), Handy über die
      `https://…ts.net`-Adresse: anmelden, Mikrofon erlauben, Spracheingabe klappt.
- [ ] Zum Schluss (optional): „JARVIS deinstallieren“ – Startmenü und Autostart weg,
      `config.yaml`/`secrets.yaml` bleiben; danach `Install.cmd` übernimmt sie wieder.
- [ ] Optional: `Uninstall.cmd -Target "%LOCALAPPDATA%\JARVIS" -Purge` aus dem entpackten Paket –
      der Ordner ist danach weg (eigene Dateien darin bleiben).

## Bedienung

Chat-Beispiele (funktionieren auch ohne LLM):

| Satz | Wirkung |
|---|---|
| „Licht an“ / „Licht aus“ | LED an/aus |
| „Helligkeit 40“, „Licht auf 20 %“ | Helligkeit |
| „Farbe rot“, „mach das Licht warmweiß“ | Farbe (rot, grün, blau, weiß, warmweiß, lila, orange, pink, gelb, #RRGGBB) |
| „Licht an, Helligkeit 40 und Farbe blau“, „Licht aus und PC sperren“ | alles nacheinander (Teil für Teil; was ohne LLM nicht verstanden wird, nennt die Antwort) |
| „Effekt Rainbow“, „Preset Abend“ | WLED-Effekt/-Preset per Name oder Nummer |
| „Wie warm ist es?“ | Sensoren lesen |
| „Starte CS2“, „Stoppe CS2“, „Welche Skripte laufen?“ | Skripte |
| „PC ausschalten“ | Bestätigungsdialog (der PC fährt erst nach „Bestätigen“ herunter) |
| „Herunterfahren abbrechen“ | `shutdown /a` |
| „lauter“, „leiser“, „Lautstärke 30“, „stumm“, „Ton an“ | Windows-Lautstärke |
| „Pause“, „Play“, „weiter“, „nächster Titel“, „vorheriger Titel“ | Medientasten |
| „PC sperren“, „Bildschirm sperren“ | PC sperren |
| „Öffne wikipedia.org“, „öffne https://…“ | Webseite im Standardbrowser (nur http/https) |
| „Starte Editor“, „Schließe Editor“, „Welche Programme laufen?“ | Programme aus `desktop.apps` (Schließen mit Bestätigung; läuft es schon, startet kein zweites; „starte …“ nimmt zuerst ein gleichnamiges Skript) |
| „Was ist auf dem Bildschirm?“, „Beschreibe den Bildschirm“ | Bildschirm beschreiben (braucht `vision.model`) |

## Sicherheit

- Nur LAN und Tailscale (IP-Filter, geprüft wird die echte TCP-Quelle, nie `X-Forwarded-For` – gilt auch für die
  Anmeldung), alles unter `/api/` außer `/api/health`, `/api/auth/info` und `/api/login` nur mit Token
  (`Authorization: Bearer …`, API-Token oder Sitzungs-Token, keine Cookies). Nach 5 falschen Tokens oder
  Passwörtern ist die IP 60 s gesperrt (429, auch für den richtigen Token – während der Sperre wird nicht
  verglichen). Anfragen ganz ohne Token zählen nicht als Fehlversuch, damit eine fremde Webseite niemanden
  aussperren kann.
- Anmeldung mit Name und Passwort ([Abschnitt 4](#4-erster-start-anmeldung-und-token)): lokal, kein Online-Konto.
  `secrets.yaml` enthält nur einen scrypt-Hash des Passworts (N=2^17, r=8, p=1, eigenes Salt), `state\sessions.json`
  nur SHA-256-Werte der Sitzungs-Tokens. Höchstens 20 falsche Anmeldungen in 15 Minuten über alle Geräte, danach
  ist nur das Anmeldeformular gesperrt (der API-Token geht weiter). Die Anfrage wird höchstens 4 KB gelesen und erst
  dann geprüft; es rechnet höchstens eine Anmeldung gleichzeitig (eine wartet, weitere bekommen sofort 503).
  Passwort, Hash und Tokens stehen nie im Log. Passwort ändern beendet alle Sitzungen. Über `http://` im Heimnetz
  ist das Passwort beim Anmelden so unverschlüsselt wie der Token – Tailscale bzw. `tailscale serve` verschlüsseln.
- Das Sprachmodell hat nur die Tools aus der Registry: keine Shell, kein Dateizugriff.
  Erfundene Tool-Namen werden abgelehnt.
- Herunterfahren passiert nur über `POST /api/confirm/<id>` – das ruft ausschließlich der
  Bestätigen-Button auf, nie das Modell. Eine Bestätigung gilt 30 s und nur einmal.
- Skripte: nur die aus `config.yaml`, Start als Argumentliste ohne Shell.
- PC-Steuerung: nur feste Aktionen und Programme aus `desktop.apps` – keine freie Maus-/Tastatursteuerung, kein
  Tippen, keine Befehlszeile, keine beliebigen Programme (Begründung in
  [Abschnitt 9](#9-pc-steuerung-feste-aktionen)). Programme schließen nur nach „Bestätigen“ in der Oberfläche.
  Webseiten nur `http`/`https`, nie lokale oder private Adressen.
- Bildschirmfotos gehen nur an das lokale Ollama, werden nie gespeichert und nie ans Handy geschickt; ihr Inhalt
  gilt als nicht vertrauenswürdige Daten (Schutz gegen Prompt-Injection): danach im selben Auftrag keine Aktion
  mehr. Webseiten öffnet das Modell nach anderen Tool-Ergebnissen nur, wenn die Adresse in deiner Nachricht steht.
- Spracheingabe: höchstens eine Erkennung gleichzeitig (eine wartet, weitere bekommen sofort „beschäftigt“); nur
  die Audioformate der Browser (Opus/Vorbis, AAC, WAV-PCM), Länge und MP4-Tabellen werden vor dem Dekodieren geprüft.
- Sprachausgabe und Spracherkennung laufen auf dem PC (Windows-Stimme, Whisper). Der Server lädt nichts nach; das
  Whisper-Modell kommt nur nach deiner Zustimmung (Installer) von Hugging Face.
- Keine Cloud-Dienste, kein Tracking. `config.yaml`, `secrets.yaml` und `state/` stehen in
  `.gitignore`.
- Die Anmeldung ändert nichts daran, was das Sprachmodell darf: Es hat weiterhin nur die festen Tools aus der
  Registry (siehe oben) – Name und Passwort schützen nur den Zugang zur Oberfläche.

## Entwicklung und Tests

```powershell
.venv\Scripts\python.exe -m pytest
```

Die Tests mocken alle Geräte und Ollama, starten nie `shutdown` und schicken nichts an echte
Geräte. Der Browser-Test für `wake.html` (`tests/web/wake.test.mjs`) läuft nur, wenn Node und
Playwright installiert sind, sonst wird er übersprungen.

Die Installer-Tests (`tests/test_installer_ps.py` mit `tests/ps/*.tests.ps1`) brauchen PowerShell 7
(`pwsh` im PATH oder Umgebungsvariable `JARVIS_PWSH`) und laufen im Testmodus `-AllowNonWindows`
auch unter Linux/macOS. `tests/test_installer_e2e.py` baut das ZIP, installiert daraus mit echtem
Server, aktualisiert und deinstalliert wieder (braucht zusätzlich uv, dauert etwas). Langsame Tests
abwählen: `pytest -m "not slow"`.

**Release-Paket bauen:**

```powershell
.venv\Scripts\python.exe scripts\build_installer.py            # -> dist\JARVIS-Setup-<version>.zip
.venv\Scripts\python.exe scripts\build_installer.py --out C:\Temp
```

Die Version kommt aus `pyproject.toml`. Das ZIP enthält einen Ordner `JARVIS-Setup-<version>\` mit
`Install.cmd`, `Uninstall.cmd`, `README.md`, `config.example.yaml`, `pyproject.toml`, `uv.lock`,
`requirements.txt`, `requirements-voice.txt`, `app\`, `web\`, `launcher\` und `scripts\` – nie `tests\`, `.venv`, `state\`,
`config.yaml`, `secrets.yaml` oder `sessions.json` (liegt so etwas in einem der Ordner – auch Kopien wie
`config.yaml.orig`, `*.bak`/`*.orig`/`*.old`, eine Datei mit einem echt aussehenden `api_token`,
auch als JSON, oder mit einem echten Passwort-Hash `scrypt$…` –, bricht der Build ab). `.ps1`/`.cmd` bekommen CRLF-Zeilenenden, alle anderen
Textdateien LF; der Build ist reproduzierbar (gleiche Quelle = gleiche SHA-256, steht in
`<zip>.sha256`, unabhängig von `core.autocrlf`). Nach Änderungen an den Abhängigkeiten
`requirements.txt` und `requirements-voice.txt` neu erzeugen (ein Test prüft, dass beide zu `uv.lock` passen):

```powershell
uv lock
uv export --frozen --no-dev --format requirements-txt -o requirements.txt
uv export --frozen --no-dev --extra voice --format requirements-txt -o requirements-voice.txt
```

Zum Entwickeln der Spracheingabe: `uv sync --extra voice`. Die Tests mocken Whisper, die Windows-Sprachausgabe,
Lautstärke, Medientasten, Fenster und Bildschirmfotos (alles Windows-Spezifische verweigert unter Linux/macOS mit
„… nur auf dem Windows-PC verfügbar“). Der langsame Installer-Test `tests/test_installer_e2e.py` installiert
auch das Extra `voice` (von pypi.org) und versucht einen Modell-Download mit `HF_HUB_OFFLINE=1` – es wird nie ein
Whisper-Modell geladen.

`.ps1`- und `.cmd`-Dateien müssen reines ASCII sein (Windows PowerShell 5.1 liest UTF-8 ohne BOM
als ANSI) und unter PowerShell 5.1 laufen – ein Test prüft beides grob.

## Fehlerbehebung

| Meldung | Lösung |
|---|---|
| „Datei öffnen – Sicherheitswarnung“ / SmartScreen beim Doppelklick auf `Install.cmd` | *Ausführen* bzw. *Weitere Informationen* → *Trotzdem ausführen* (unbedenklich, siehe [Installation](#1-installation)); oder künftig das ZIP vor dem Entpacken freigeben (Eigenschaften → Zulassen) |
| Installer: „Dieses Fenster läuft mit Administratorrechten“ | `Install.cmd` normal per Doppelklick starten, nicht „Als Administrator ausführen“ |
| Installer: „Im Quellordner … fehlen Programmdateien … OneDrive“ | ZIP z. B. nach `C:\JARVIS-Setup` entpacken (nicht in einen OneDrive-Ordner) und `Install.cmd` dort starten |
| Installer: „Der Zielordner … ist nicht leer und enthält keine JARVIS-Installation“ | einen leeren oder neuen Unterordner angeben, z. B. `-Target "D:\Tools\JARVIS"` |
| Installer: „Der Pfad bei -Target endet vermutlich mit \"“ | `-Target` ohne abschließenden Backslash angeben: `-Target "D:\JARVIS"` |
| Installer: „… aus dem Installationsordner gestartet, aber der Installationsmarker fehlt oder ist beschädigt“ | Installationspaket neu entpacken und dessen `Install.cmd` starten (Einstellungen bleiben erhalten) |
| Installer: „Weder uv noch Python 3.11 … gefunden“ | dem uv-Download zustimmen (am einfachsten) oder Python 3.11+ von python.org ohne Adminrechte installieren (Haken bei „Use admin privileges when installing py.exe“ entfernen), dann `Install.cmd` erneut |
| Installer: „Python aus dem Microsoft Store wird nicht verwendet“ / „.venv … wurde nicht angelegt“ | dem uv-Download zustimmen oder Python von python.org bzw. den „Python install manager“ nehmen |
| Installer: pip-Fehler beim Einrichten der `.venv` | Internetverbindung zu pypi.org prüfen; oder dem uv-Download zustimmen (uv bringt ein passendes Python mit) |
| Installer: „installiert, aber nicht gestartet“ / „Port 8765 ist belegt“ | anderes Programm (oder eine alte JARVIS-Instanz, der Installer nennt deren Ordner) beenden – oder `Install.cmd` erneut, „Konfiguration jetzt anpassen?“ = j, anderen Port wählen (Firewall-Regeln mit dem neuen Port anlegen) |
| „Abgebrochen (Strg+C)“, danach „Batchvorgang abbrechen (J/N)?“ | mit J bestätigen und `Install.cmd` bzw. `Uninstall.cmd` einfach erneut starten – Einstellungen bleiben erhalten |
| „JARVIS starten“ (Startmenü) meldet „JARVIS antwortet nicht“ | die angezeigten Log-Zeilen bzw. den Hinweis darunter lesen (Port belegt, `config.yaml` fehlerhaft …); Log: `state\logs\server.log` |
| Deinstallation: „keinen Installationsmarker“ | Ordner ist keine Installer-Installation – dann von Hand aufräumen |
| „Konfigurationsdatei nicht gefunden“ | `Install.cmd` erneut starten (oder von Hand: `copy config.example.yaml config.yaml`) |
| „config.yaml ist nicht UTF-8-kodiert“ | Datei im Editor mit Codierung **UTF-8** speichern (nicht „ANSI“) |
| „config.yaml ist ungültig: … unbekannter Schlüssel“ | Tippfehler im Schlüssel, siehe `config.example.yaml` |
| Änderung in `config.yaml` wirkt nicht | JARVIS neu starten (Startmenü: beenden, dann starten) |
| „… keine gültige IP-Adresse“ / „Ungültige … Adresse“ | Tippfehler in der Adresse (vier Zahlen von 0 bis 255, ohne führende Nullen, z. B. `192.168.0.50`) |
| „… noch nicht eingerichtet“ | TODO-Wert in `config.yaml` ausfüllen |
| Statusleiste „LLM offline“ | Ollama läuft nicht – Buttons und Regel-Parser gehen trotzdem |
| „Modell … ist nicht installiert“ | `ollama pull <name>` oder anderen Namen eintragen |
| „Modell … unterstützt keine Tools“ | `scripts\pick_model.py` ausführen |
| Sensor „404“ | Name in `entity_id` prüfen, `web_server:` in ESPHome ergänzen |
| Handy erreicht nichts | Tailscale aktiv? Firewall-Regeln gesetzt ([Abschnitt 5](#5-windows-firewall))? `http://` statt `https://`? |
| Handy erreicht nichts, **obwohl** die Firewall-Regeln gesetzt sind | Block-Regeln für Python löschen (dritter Befehl in [Abschnitt 5](#5-windows-firewall)); Heimnetz auf „Privat“ stellen (`Get-NetConnectionProfile`) |
| HTTP 403 | Anfrage kommt nicht aus LAN/Tailscale |
| HTTP 429 / „Zu viele Fehlversuche. Gesperrt für … s.“ | 5 falsche Tokens oder Passwörter von dieser Adresse – 60 s warten, dann richtig anmelden (über `tailscale serve` zählen alle HTTPS-Zugriffe gemeinsam) |
| Anmelden: „Name oder Passwort falsch.“ (401) | Groß-/Kleinschreibung beim Passwort prüfen (beim Namen egal). Vergessen? Neues Passwort setzen: `Install.cmd` erneut (Schritt 6) oder `.venv\Scripts\python.exe -m app.setup_wizard login --secrets secrets.yaml` im JARVIS-Ordner ([Abschnitt 4](#4-erster-start-anmeldung-und-token)) – oder „Mit API-Token anmelden“ |
| „Bitte erneut anmelden.“ / „Sitzung abgelaufen. Bitte erneut anmelden.“ (401) | Abgemeldet, Passwort/Name am PC geändert, Anmeldung entfernt, 90 Tage nicht benutzt oder mehr als 20 Geräte angemeldet – einfach neu anmelden |
| Anmelden: „Kein Login eingerichtet …“ (409) | Am PC ist keine Anmeldung mit Name und Passwort eingerichtet (oder sie wurde entfernt): `Install.cmd` erneut (Schritt 6) oder den Befehl aus der Meldung ausführen; bis dahin mit dem API-Token anmelden |
| Anmelden: „Zu viele fehlgeschlagene Anmeldungen – Anmelden ist für etwa … min gesperrt“ (429) | Mehr als 20 falsche Anmeldungen in 15 Minuten (von irgendeinem Gerät im Netz) – warten (höchstens 15 Minuten) oder mit dem API-Token anmelden; gehäuft ohne eigenes Zutun: rät da jemand im Heimnetz? |
| Anmelden: „Gerade läuft schon eine Anmeldung – bitte gleich noch einmal versuchen.“ (503) | Zwei Anmeldungen werden gerade geprüft (scrypt braucht kurz viel Speicher) – einen Moment warten und noch einmal |
| Installer/Assistent: „secrets.yaml ist kein gültiges YAML …“ bzw. „JARVIS kann nicht starten: … secrets.yaml …“ | `secrets.yaml` wurde von Hand beschädigt: im Editor reparieren (Einträge `api_token:` und ggf. `login:`) oder löschen – dann gibt es einen neuen Token, und die Anmeldung muss neu eingerichtet werden (`Install.cmd` erneut) |
| „… ist nur auf dem Windows-PC verfügbar.“ | PC-Steuerung, Bildschirm und Sprachausgabe gibt es nur unter Windows (auf einem Entwicklungsrechner normal) |
| „PC-Steuerung ist ausgeschaltet (desktop.enabled …)“ / „Webseiten öffnen ist ausgeschaltet …“ | `desktop.enabled` bzw. `desktop.allow_open_url` auf `true` (Assistent Schritt 7) |
| „Unbekanntes Programm '…'. Verfügbar: …“ / „Programm für '…' nicht gefunden: erstes Element von command prüfen.“ | Programm in `desktop.apps` eintragen bzw. Pfad in `command` korrigieren ([Abschnitt 9](#9-pc-steuerung-feste-aktionen)) |
| „Die Domain … ist nicht freigegeben (erlaubt: …)“ | `desktop.allowed_domains` ist eine Liste der einzig erlaubten Domains: Domain ergänzen oder die Liste leeren (`[]` = alle öffentlichen Domains) |
| „Lokale oder private Adressen öffne ich nicht …“ / „… ist ein Name im Heimnetz …“ / „… zeigt auf eine Adresse im Heimnetz oder auf diesen PC …“ | gewollt (Schutz der Geräte im Heimnetz) – Router & Co. selbst im Browser öffnen. Heimnetz-Namen wie `fritz.box` gehen nur, wenn sie in `desktop.allowed_domains` stehen – **dann sind aber NUR noch die eingetragenen Domains erlaubt** (alle gewünschten Seiten mit eintragen) |
| „Gesperrt: Nach einer Bildschirmbeschreibung führe ich im selben Auftrag keine Aktion aus …“ | gewollt (Schutz gegen Prompt-Injection vom Bildschirm) – den Befehl in einer neuen Nachricht selbst geben |
| „Gesperrt: Diese Adresse hast du nicht selbst genannt …“ | gewollt (Schutz gegen Texte von Geräten/Tools) – die Adresse in der Nachricht nennen, z. B. „öffne wikipedia.org“ |
| „Zu viele Tool-Aufrufe auf einmal …“ / „Der Bildschirm wurde in diesem Auftrag schon beschrieben.“ | Schutz gegen Schleifen des Sprachmodells – Befehle einzeln geben |
| „Windows hat den Fokuswechsel verweigert; … wartet in der Taskleiste (blinkt) …“ | Windows-Schutz gegen Fenster, die sich vordrängeln (vom Browser am PC fast immer) – in der Taskleiste anklicken |
| „Der PC ist gesperrt – Medientasten gehen erst nach dem Entsperren.“ | PC entsperren; gesperrt nimmt Windows keine Medientasten von Programmen an |
| „… läuft schon (nach vorne holen: …)“ | gewollt: kein zweites Exemplar – „<Programm> nach vorne“ sagen oder im PC-Panel nach vorne holen |
| „Kein Vision-Modell eingerichtet: vision.model …“ | Vision-Modell wählen ([Abschnitt 3](#3-modell-auswählen)), `Install.cmd` → „Konfiguration anpassen“ = j, Schritt 6 |
| „Vision-Modell '…' ist nicht installiert (ollama pull …)“ | Modell selbst mit `ollama pull <name>` ziehen oder anderen Namen eintragen |
| „Bildschirmfotos gehen nur an ein lokales Ollama: llm.base_url …“ | `llm.base_url` auf `http://127.0.0.1:11434` stellen |
| „Bildschirmfoto fehlgeschlagen (PC gesperrt …)“ | PC entsperren; bei mehreren Bildschirmen `vision.monitor` prüfen |
| „Keine deutsche SAPI-Stimme installiert – es spricht die Windows-Standardstimme.“ | Mit deutschem Windows ist meist eine deutsche Stimme dabei (z. B. „Hedda“); sonst `voice.tts.voice` auf einen Teil des Namens einer installierten Stimme setzen. Welche Stimme JARVIS nutzt, zeigt das System-Panel. (Zusätzliche Stimmen über die Windows-Spracheinstellungen sind nicht geprüft.) |
| „Sprachausgabe ist ausgeschaltet (voice.tts.enabled …)“ | Assistent Schritt 8 oder `voice.tts.enabled: true` |
| „Spracheingabe ist ausgeschaltet (voice.stt.enabled …)“ | Assistent Schritt 8 („Spracheingabe einschalten?“ = j), danach fragt der Installer nach den Downloads |
| Installer: „Das Zusatzpaket konnte nicht installiert werden …“ | Meldung darüber lesen, Internetverbindung zu pypi.org prüfen und `Install.cmd` erneut starten; JARVIS läuft solange ohne Spracheingabe weiter |
| „Spracheingabe ist nicht installiert (Paket faster-whisper fehlt) …“ | `Install.cmd` erneut und dem Zusatzpaket zustimmen (oder `Install.cmd -InstallVoice`); ohne Installer siehe [Abschnitt 11](#11-stimme-sprachausgabe-und-spracheingabe) (pip im JARVIS-Ordner) |
| „… faster-whisper ist installiert, lässt sich aber nicht laden … Visual C++ …“ (Installer: Exitcode 4) | „Microsoft Visual C++ Redistributable (x64)“ von <https://aka.ms/vs/17/release/vc_redist.x64.exe> installieren (fragt nach einem Administrator), dann JARVIS neu starten bzw. `Install.cmd` erneut |
| „Die Spracherkennung ist gerade beschäftigt …“ | Eine Erkennung läuft schon – kurz warten und noch einmal |
| „Whisper-Modell '…' ist noch nicht heruntergeladen …“ / „Download des Whisper-Modells fehlgeschlagen“ | Internetverbindung zu huggingface.co prüfen, dann `Install.cmd` erneut – oder in PowerShell `cd "$env:LOCALAPPDATA\JARVIS"; .venv\Scripts\python.exe -m app.voice.stt --download --config config.yaml` |
| Mikrofon-Knopf: „Das Mikrofon geht im Browser nur über HTTPS …“ | am Handy die `https://…ts.net`-Adresse nutzen ([Abschnitt 12](#12-spracheingabe-am-handy-tailscale-https)) |
| Browser fragt nicht nach dem Mikrofon / Zugriff verweigert | In den Website-Einstellungen des Browsers das Mikrofon für die JARVIS-Adresse erlauben; am PC in Windows unter *Datenschutz → Mikrofon* den Zugriff für den Browser erlauben |
| `tailscale serve` zeigt einen Link statt einer Adresse | HTTPS für das Tailnet in der Tailscale-Admin-Konsole einschalten (Link öffnen), dann den Befehl wiederholen |
