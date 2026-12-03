# Bedienbarkeit und Lesbarkeit auf Tablets: Prüfung

Stand: 03.12.2026, Feldbuch-NT 0.12.5 · Nur Prüfung und Vorschläge, außer der Spaltenanordnung der Rechenparameter ist nichts umgesetzt.

## Kurzfassung

- **Beide Tablets haben fast gleich viel Platz.** Entscheidend ist nicht die Auflösung in Bildpunkten, sondern die Fläche in
  Punkten (Bildpunkte geteilt durch die Windows-Skalierung). Das Toughpad mit 1200 × 800 bei 100 % und das Full-HD-Tablet bei
  150 % liegen beide bei rund 1200–1280 × 650–730 Punkten.
- **Hauptproblem ist die Größe der Bedienelemente, nicht die Auflösung.** Die meisten Knöpfe, Häkchen und Felder sind
  18–20 Punkte hoch. Auf dem Toughpad (100 %) sind das gut 3 mm, empfohlen sind für Finger 7–9 mm. Fließtext ist etwa 2 mm hoch,
  Hinweistexte etwa 1,5 mm.
- **Getrennte Parametersätze je Auflösung sind nicht sinnvoll.** Besser sind drei Stellgrößen, die auf jedem Gerät gleich
  wirken: ein **Touch-Modus** (größere Bedienelemente), eine einstellbare **Bedienungsgröße** (Zoom) und **Größenklassen** nach
  verfügbarer Fläche (kompakt, normal, breit), wie jetzt bei den Rechenparametern. Das passt auch zu Android, wo es nur
  Punkte (dp) gibt.

## 1. Grundlage

Geprüft wurden alle Masken des Hauptfensters und die Modulfenster mit dem Prüffoto-Werkzeug (`src/gui/bildschirmfoto.rs`, nur
Debug-Build), dazu der Programmcode. Nachgebildet wurden:

| Gerät | Bildpunkte | Skalierung | Nutzfläche in Punkten¹ | Rechenparameter |
|---|---|---|---|---|
| Toughpad | 1200 × 800 | 100 % | 1200 × 730 | 3 Spalten |
| Toughpad, falls 125 % eingestellt² | 1200 × 800 | 125 % | 960 × 575 | 2 Spalten |
| Full-HD-Tablet | 1920 × 1080 | 150 % | 1280 × 660 | 3 Spalten |
| Full-HD-Tablet | 1920 × 1080 | 125 % | 1536 × 790 | 3 Spalten |
| Bildschirm über Full HD, z. B. 2560 × 1440 | 2560 × 1440 | 100 % | 2560 × 1370 | 4 Spalten |

¹ Fenster maximiert, Taskleiste und Titelleiste abgezogen.
² Im Code (`src/gui/dxf_viewer/gnss.rs`) ist für das Toughpad FZ-M1 „1280 Pixel bei 125 %“ vermerkt. Bitte am Gerät unter
Einstellungen › Anzeige › Skalierung nachsehen. Bei 125 % ist der Platz deutlich knapper als bei 100 %.

**Maße der Bedienelemente** (egui-Vorgaben, im Programm nicht verändert):

| Element | Größe | Toughpad 100 % | Full HD 150 % (≈ 10–12″) | Empfehlung Touch |
|---|---|---|---|---|
| Standardknopf, Feld, Auswahlliste | 18 pt hoch | ≈ 3,1 mm | ≈ 3,5 mm | 7–9 mm (≈ 40–48 pt) |
| Häkchen, Optionsknopf | ≈ 14 pt | ≈ 2,4 mm | ≈ 2,7 mm | ≥ 7 mm Trefferfläche |
| Fließtext | 12,5 pt | ≈ 2,1 mm | ≈ 2,4 mm | ≥ 2,5–3 mm im Freien |
| Hinweistext `.small()` | 9 pt | ≈ 1,5 mm | ≈ 1,7 mm | ≥ 2,2 mm |
| Große Farbknöpfe (Hauptmenü, Zielverfolgung) | 40–60 pt | 7–10 mm | 8–12 mm | passt |

## 2. Befunde

| Nr | Befund | Wo (Beispiele) |
|---|---|---|
| B1 | Standardknöpfe und Felder 18–20 pt hoch, eng beieinander (3 pt Abstand): schwer zu treffen, Fehlgriffe | Zurück-Knopf, Projekt, Datenmanager, Konvertierung, Absteckung, Polarpunkte, GNSS-Reiter, DXF-Viewer-Felder |
| B2 | Kleine Schrift: 9 pt (`.small()`), feste 11/12 pt in Knöpfen und Beschriftungen | Kommunikation (Protokolldatei, Ziel), DXF-Viewer-Leiste (IH, eL, eQ, ZH, Nr, Code), GNSS-Knöpfe, Extraktion, Konvertierung („Tipp …“) |
| B3 | 76 Hinweise nur als Tooltip (Maus darüber halten), am Touchgerät nicht erreichbar | GNSS-Werkzeugleiste, Rechenparameter, Kommunikation |
| B4 | Bedienung nur mit Maus: Doppelklick, Rechtsklick-Menü, „mit gedrückter Maustaste über die ✓-Spalte fahren“ | Absteckung (Doppelklick), DXF-Auswahl, Tabelle Freie Stationierung (Kontextmenü), Konvertierung |
| B5 | 17 Zahlenfelder als Zieh-Regler (DragValue): Beim Wischen zum Scrollen kann ein Wert versehentlich verstellt werden; Eingabe über Ziehen ist ungenau | Rechenparameter, Polarpunkte, DXF-Export |
| B6 | Bildschirmtastatur nur auf erkannten Panasonic-Geräten aktiv. Das Full-HD-Tablet ohne Panasonic-BIOS bekommt sie nicht und ist auf die Windows-Tastatur angewiesen, die Felder verdecken kann | `bildschirmtastatur::installiere` |
| B7 | Tabellenüberschriften werden bei schmalem Fenster abgeschnitten („Berechne“, „Strecke [m“) | Polarpunkte, Freie Stationierung |
| B8 | GNSS-Fenster: Menüleiste und Reiter brauchen zwei Zeilen, Reiter sind kleine Textknöpfe | GNSS-Vermessung |
| B9 | Messgerät-Kommunikation ist bei 1200 Punkten etwa 20 Punkte zu breit (waagerechter Scrollbalken) | Kommunikation |
| B10 | Hellgraue Hinweis- und gesperrte Texte haben im Sonnenlicht wenig Kontrast | überall |
| B11 | Viel Leerraum bei gleichzeitig kleinen Knöpfen | Absteckung (Knopfspalte 260 pt), Projekt, Info |
| B12 | Modulfenster als eigene Windows-Fenster: auf Tablets schlecht zu wechseln; unter Android gibt es keine Mehrfenster (egui bettet sie dort ein) | Freie Stationierung, Polarpunkte, GNSS, DXF-Viewer |
| B13 | Gut gelöst: Hauptmenü mit großen Farbknöpfen, Zielverfolgungsknöpfe, kompakte GNSS-Leiste im DXF-Viewer, sichtbare Scrollbalken (seit 0.12.4), Rechenparameter jetzt 1–4-spaltig | – |

## 3. Vorschläge zur Entscheidung

Nutzen: ●●● groß, ●● mittel, ● gering. Aufwand: klein (≤ ½ Tag), mittel (1–2 Tage), groß (> 2 Tage).

| Nr | Vorschlag | Behebt | Nutzen Toughpad | Nutzen Full HD | Aufwand | Für Android nötig | Umsetzen? |
|---|---|---|---|---|---|---|---|
| V1 | **Touch-Modus**: zentrale Stilfunktion mit größeren Maßen (Knopfhöhe 40 pt, Abstände 8 pt, Häkchen/Optionsknöpfe 22 pt, Innenabstand der Knöpfe 8 × 6 pt, Schrift 15 pt, klein 12 pt). Schalter in den Einstellungen; Vorgabe „an“, sobald eine Touch-Eingabe erkannt wird | B1, B2 | ●●● | ●●● | mittel (Masken mit festen Breiten nachprüfen) | ja | |
| V2 | **Bedienungsgröße** (Zoom 90–150 %) in den Einstellungen, am Desktop zusätzlich Strg + / Strg − | B1, B2 | ●●● | ●● | klein | ja | |
| V3 | Feste Schriftgrößen (11/12 pt, `.small()`) durch benannte Textstile ersetzen, kleinste Schrift 12 pt | B2 | ●●● | ●● | klein–mittel | ja | |
| V4 | Zieh-Regler durch Zahlenfelder mit Bildschirmtastatur ersetzen (oder Ziehen im Touch-Modus abschalten) | B5 | ●●● | ●●● | mittel | ja | |
| V5 | Bildschirmtastatur unabhängig vom Hersteller: automatisch bei Touch-Eingabe, Schalter in den Einstellungen | B6 | ● | ●●● | klein | (Android hat eigene) | |
| V6 | Wichtige Tooltips als sichtbaren Text oder als ⓘ-Knopf zum Antippen; reine Zusatzinfos bleiben Tooltip | B3 | ●● | ●● | mittel | ja | |
| V7 | Maus-Gesten ersetzen: Doppelklick → Knopf „Übernehmen“, Rechtsklick-Menü → Knopf „⋯“ in der Zeile, Überstreichen → Knopf „Bereich markieren“ | B4 | ●● | ●● | klein–mittel | ja | |
| V8 | **Größenklassen** nach verfügbarer Breite in Punkten (kompakt < 1000, normal 1000–1600, breit > 1600) als gemeinsame Funktion; vorhandene Sonderfälle (kompakte GNSS-Leiste, Rechenparameter) darauf umstellen | B9, B11 | ●● | ●● | mittel | ja | |
| V9 | Probeverfahren der Rechenparameter (Spaltenzahl ohne Überstand) als gemeinsames Bauteil für Kommunikation, Projektdaten und Berechnungen | B9 | ●● | ● | mittel | ja | |
| V10 | Tabellen: Überschriften umbrechen statt abschneiden, Spaltenbreite mindestens Überschrift, Zeilenhöhe 32 pt im Touch-Modus | B7 | ●● | ●● | mittel | ja | |
| V11 | GNSS-Fenster: Menü und Reiter in einer Leiste, Reiter als größere Kacheln, Menü bei „kompakt“ hinter „☰“ | B8 | ●● | ● | mittel | ja | |
| V12 | Kontrast für den Außeneinsatz: Hinweistexte dunkler, optional ein Sonnenlicht-Thema (schwarz auf weiß, kräftige Rahmen) | B10 | ●● | ●● | klein | ja | |
| V13 | Kleine Seiten aufräumen: Absteckung, Projekt, Datenmanager mit großen Knöpfen über die volle Breite; Zurück-Knopf als große Kopfleiste | B1, B11 | ●● | ●● | klein | ja | |
| V14 | Scrollbalken im Touch-Modus 20 pt breit | B1 | ● | ● | klein | ja | |
| V15 | Modulfenster auf Tablets als Vollbildseiten im Hauptfenster (Navigation wie im Hauptmenü) statt eigener Windows-Fenster; am Desktop wahlweise weiter als Fenster | B12 | ●● | ●● | groß | ja (Voraussetzung) | |

**Empfohlene Reihenfolge:** V2 und V5 (klein, sofort spürbar), dann V1 mit V3 und V14 als ein Paket „Touch-Modus“, danach V4,
V7 und V13. V15 erst, wenn die Android-Fassung konkret wird.

## 4. Unterschiedliche GUI-Parameter für die Auflösungen?

**Nein, nicht nach Auflösung.** Begründung:

1. Die Auflösung allein sagt nichts über die Bedienbarkeit. Das Full-HD-Tablet bei 150 % bietet in Punkten praktisch dieselbe
   Fläche wie das Toughpad bei 100 %. Ein eigener Satz „für 1920 × 1080“ würde auf einem Full-HD-Bildschirm mit 100 % falsch wirken.
2. Windows (und Android) rechnen die Bildschirmdichte bereits über die Skalierung heraus. egui arbeitet in Punkten, die bei
   richtiger Skalierung auf allen Geräten ungefähr gleich groß sind.
3. Was sich wirklich unterscheidet, sind drei Dinge, und jedes hat eine eigene, geräteunabhängige Stellgröße:

| Was sich unterscheidet | Stellgröße | Bestimmt durch |
|---|---|---|
| Finger oder Maus | Touch-Modus (V1) | erkannte Touch-Eingabe, Schalter in den Einstellungen |
| Persönliche Vorliebe, Sehschärfe, Sonnenlicht | Bedienungsgröße (V2) | Einstellung, gespeichert je Gerät |
| Verfügbare Fläche (Fenstergröße, Hoch-/Querformat) | Größenklasse und Spaltenzahl (V8, V9) | verfügbare Breite in Punkten, laufend |

Damit gibt es einen einzigen Satz von Layoutregeln. Die Geräteerkennung (`ist_panasonic_toughpad`) wird für die Oberfläche nicht
mehr gebraucht, nur noch für gerätespezifische Funktionen.

**Gerätespezifische Einstellungen speichern:** Bedienungsgröße und Touch-Modus gehören in die Einstellungen des Geräts (nicht in
die Projektdaten), damit dasselbe Projekt auf Toughpad und Full-HD-Tablet jeweils passend erscheint.

## 5. Gedanken zur Portierung auf Android

**Was schon passt:**

- egui/eframe läuft grundsätzlich unter Android (über `android-activity` und winit), allerdings weniger ausgereift als unter
  Windows.
- Die Fachlogik (Berechnungen, CSV, GeoCOM-Protokoll, Rohprotokoll) ist weitgehend frei von der Oberfläche.
- Punkte entsprechen unter Android den dp. Größenklassen und Touch-Modus funktionieren dort unverändert.

**Was die Oberfläche dafür braucht** (ohnehin sinnvoll für die Tablets):

- Keine festen Breiten in Bildpunkten, Layouts nach Größenklassen. Telefone haben im Hochformat nur etwa 360–420 dp Breite, also
  muss jede Maske einspaltig funktionieren.
- Keine Bedienung, die Hover, Rechtsklick, Doppelklick oder Tastenkürzel voraussetzt (V3, V6, V7).
- Keine zwingend eigenen Fenster für Arbeitsabläufe (V15). egui bettet sie unter Android als innere Fenster ein, das ist auf einem
  Telefon kaum bedienbar.
- Zurück-Taste des Systems und Lebenszyklus beachten: Pause/Fortsetzen ohne Datenverlust, Zustand vor dem Beenden speichern.

**Was außerhalb der Oberfläche anders ist** (Plattformschicht nötig, `cfg(target_os = "android")`):

| Bereich | Windows heute | Android |
|---|---|---|
| Dateiauswahl | `rfd` (Windows-Dialoge) | Storage Access Framework über JNI; `rfd` gibt es dort nicht |
| Serielle Schnittstelle / Bluetooth | `serialport`, COM-Port | Bluetooth SPP über die Android-API (JNI), keine COM-Ports |
| Geräteerkennung | Registry über `reg` | Build-Angaben über JNI |
| Update | EXE austauschen | Play Store oder APK, eigener Mechanismus entfällt |
| Einzelinstanz | Sperrdatei | entfällt (Android startet eine Instanz) |
| Pfade | NextCloud-Ordner, Benutzerordner | App-Speicher; Datenaustausch über Freigabe oder Cloud-App |
| Bildschirmtastatur | eigene | Systemtastatur (IME); die eigene wäre zusätzlich möglich |

**Empfehlung für die Architektur:** Einen Modul-Bereich `plattform` mit klaren Schnittstellen anlegen (Dateien wählen,
Schnittstelle öffnen, Gerät erkennen, Update) und die Windows-Teile dorthin verschieben. Die Oberfläche spricht nur noch diese
Schnittstellen an. Das kann schrittweise geschehen, jeweils wenn ein Bereich ohnehin angefasst wird.

## 6. Umgesetzt in 0.12.5: Rechenparameter

- Die Bereiche werden in Lesereihenfolge so auf die Spalten verteilt, dass die höchste Spalte möglichst niedrig ist.
- Die Spaltenzahl richtet sich danach, ob jeder Bereich ohne Überstand in eine Spalte passt. Das wird unsichtbar geprüft, nur wenn
  sich die Fensterbreite ändert: einspaltig bis dreispaltig, vierspaltig nur bei einem Fenster über 1920 Bildpunkten Breite.
- Lange Beschriftungen brechen um (höchstens 180 pt breit), Auswahllisten sind 120 pt breit und kürzen ihren Text (beim Öffnen
  steht er vollständig da). Damit passen bei etwa 1200 Punkten drei Spalten.
- Beim Verkleinern wird sofort umgeschaltet, beim Vergrößern erst mit 24 pt Reserve, damit die Darstellung nicht hin- und
  herspringt.
- Das Rechenparameter-Fenster in Freier Stationierung und Polarpunkten öffnet so breit, dass drei Spalten Platz haben, höchstens
  bildschirmgroß.

**Prüffoto-Werkzeug** (nur Debug-Build): `FELDBUCH_FOTO="<Modul>=<datei.png>"`, `FELDBUCH_FOTO_GROESSE="<b>x<h>"` (Punkte) und
`FELDBUCH_FOTO_ZOOM="<faktor>"`. Modulnamen wie im Hauptmenü, „Start“ für das Hauptmenü selbst. Damit lassen sich Änderungen an der
Oberfläche für beide Tablets ohne Gerät begutachten.
