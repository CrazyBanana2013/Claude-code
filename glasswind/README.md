# Glasswind

Lüftersteuerung für den Desktop, geschrieben in Rust (egui), mit einer Oberfläche im
Liquid-Glass-Stil von iOS 26: schwebende Glas-Tab-Leiste mit Linse, Glaskarten mit
Lichtkante, Kontrollzentrum-Kacheln und weiche Farbflächen im Hintergrund.

Die Idee – Ausgänge, Drehzahlen und Kurven getrennt verwalten – ist angelehnt an das
Projekt *FanControl* auf GitHub; Code und Gestaltung sind eine eigenständige Umsetzung.

![Übersicht](docs/uebersicht.jpg)

| Kurven-Editor | Lüfter (hell) |
| --- | --- |
| ![Kurven](docs/kurven.jpg) | ![Lüfter](docs/luefter-hell.jpg) |

## Funktionen

- **Übersicht** – Ringanzeigen für CPU und GPU, Lüfterliste mit drehenden Symbolen,
  Schnellsteuerung wie im Kontrollzentrum (Boost, Pausieren, Dunkelmodus, Animationen)
  und hohe Regler pro Lüfter: Ziehen stellt einen festen Wert ein.
- **Lüfter** – pro Ausgang: Software-Steuerung an/aus (aus = BIOS regelt),
  *Manuell* oder *Kurve*, Feinabstimmung (Anstieg/Abfall in %/s, Minimum,
  Abschalten unter x %, Offset).
- **Kurven** – Graph (Punkte ziehen, Doppelklick fügt hinzu, Rechtsklick entfernt),
  Linear, Konstant, Schwelle (Leerlauf/Last mit Schaltabstand) und Mix
  (Maximum/Minimum/Mittelwert anderer Kurven), Hysterese, Live-Markierung.
- **Sensoren** – alle Temperaturen und Drehzahlen mit Verlauf der letzten 2½ Minuten.
- **Einstellungen** – Hell/Dunkel, Animationen, Messintervall, Hardware-Infos.

## Windows

1. [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases)
   herunterladen, entpacken und per Rechtsklick **als Administrator** starten.
2. Dort **Options → Remote Web Server → Run** einschalten (Port 8085).
   Mit *Options → Run On Windows Startup* läuft es künftig automatisch.
3. `glasswind.exe` starten – fertig. Läuft LibreHardwareMonitor noch nicht, zeigt
   Glasswind eine Anleitung und verbindet sich von selbst, sobald der Web-Server
   erreichbar ist. Mit **Demo ansehen** lässt sich alles ohne Hardware ausprobieren.

![Einrichtung unter Windows](docs/windows-einrichtung.jpg)

Die fertige `glasswind.exe` baut die GitHub-Action *Windows-Build* bei jedem Push
(Artefakt `glasswind-windows`). Selbst bauen: Rust installieren, dann
`cargo build --release` – die Datei liegt in `target\release\glasswind.exe`.

Glasswind liest `data.json` des Web-Servers und setzt Ausgänge über
`/Sensor?action=Set&id=…&value=…`. Deaktivierte Ausgänge und beim Beenden alle
gesteuerten Ausgänge bekommen `value=null` – damit übernimmt wieder das BIOS bzw. der
Grafiktreiber. Ein anderer Port: `glasswind.exe --lhm http://127.0.0.1:9000`.

Nicht gleichzeitig mit FanControl oder Herstellertools (Armoury Crate, iCUE, MSI
Center …) betreiben – sonst stellen sich die Programme gegenseitig die Lüfter um.

## Starten (Linux, macOS)

```sh
cargo run --release -- --demo           # simulierte Hardware, läuft überall
cargo run --release                     # Linux: echte Sensoren über hwmon
sudo ./target/release/glasswind         # Linux: Lüfter auch setzen (braucht root)
./target/release/glasswind --tab kurven # mit einer bestimmten Seite starten
```

Ohne erkannte Hardware startet Glasswind unter Linux und macOS im Demo-Modus. Das
Demo-Modell reagiert auf deine Einstellungen: mehr Luft → kühlere Komponenten.

## Hardware und Sicherheit

- **Windows**: über LibreHardwareMonitor (siehe oben) – Mainboard-Chips von Nuvoton,
  ITE, Fintek u. a. sowie NVIDIA- und AMD-Grafikkarten.
- **Linux**: Sensoren und PWM-Ausgänge kommen aus `/sys/class/hwmon`
  (`tempN_input`, `fanN_input`, `pwmN`, `pwmN_enable`). Für Mainboards muss der
  passende Treiber geladen sein (z. B. `nct6775`, `it87`); AMD-Grafikkarten
  (`amdgpu`) funktionieren direkt. NVIDIA-Karten stellen ihre Lüfter nicht über
  hwmon bereit.
- Neue Ausgänge starten **ausgeschaltet** – das BIOS regelt, bis du die Steuerung
  einschaltest.
- Beim Beenden – auch mit Strg+C oder SIGTERM – gibt Glasswind alle Ausgänge zurück
  (Linux: ursprünglicher `pwmN_enable`-Wert, Windows: `value=null`), das BIOS
  übernimmt also wieder.
- macOS: Oberfläche und Demo-Modus laufen, ein Hardware-Backend gibt es dafür nicht.

## Konfiguration

Gespeichert als JSON unter `~/.config/glasswind/config.json`
(Demo: `config-demo.json`; Windows `%APPDATA%\glasswind`, macOS
`~/Library/Application Support/glasswind`). Mit `sudo` gestartet liegt sie im
Konfigurationsordner von root.

## Aufbau

```
src/
  main.rs         Argumente, Fenster, Strg+C-Behandlung
  curve.rs        Kurventypen und Auswertung (mit Tests)
  config.rs       Konfiguration, Standardkurven, Speichern
  engine.rs       Regel-Thread: lesen → Kurven → glätten → setzen
  hw/lhm.rs       Windows-Backend (LibreHardwareMonitor-Web-API)
  hw/hwmon.rs     Linux-Backend
  hw/sim.rs       Demo-Hardware mit thermischem Modell
  ui/glass.rs     Glas-Zeichnung: Verläufe, Lichtkante, Linsenrand, Hintergrund
  ui/widgets.rs   Schalter, Regler, Segmente, Kacheln, Symbole
  ui/setup.rs     Einrichtungshilfe, solange keine Verbindung besteht
  ui/*.rs         Seiten
```

Hinweis zum Look: egui kann den Hintergrund nicht weichzeichnen. Der Glaseffekt
entsteht aus halbtransparenten Verlaufs-Meshes, einem helleren Linsenrand und einer
Lichtkante, deren Helligkeit vom Lichteinfall abhängt; die Tab-Leiste bekommt eine
milchige Grundschicht, damit darunter scrollender Inhalt gedämpft wird.

## Lizenz

Code: MIT. Schrift Inter: SIL Open Font License 1.1 (`assets/fonts/OFL.txt`).
