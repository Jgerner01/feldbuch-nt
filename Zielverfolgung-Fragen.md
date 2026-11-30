# Zielverfolgung iCR70 – Fragenkatalog

Grundlage: [Zielverfolgung.md](Zielverfolgung.md), abgeglichen mit dem Quellcode 0.11.2 (29.11.2026).

**So ausfüllen:** In die Spalte „Antwort“ eintragen: **A** = ausführen, **S** = später, **V** = verwerfen.
Bei Fragen mit Varianten den Buchstaben (a, b, c) eintragen.
**Ein leeres Feld heißt: Der Vorschlag gilt** (außer in Teil 1, dort sind Angaben nötig).
Kapitelangaben (Kap.) beziehen sich auf Zielverfolgung.md.

---

## 1. Vorab zu klären (nur von dir zu beantworten)

| Nr | Frage | Antwort |
|---|---|---|
| 1.1 | Ist ein iCR70 vorhanden? a) ja, eigenes · b) ja, leihweise · c) noch nicht | a |
| 1.2 | Ist GeoCOM am iCR70 freigeschaltet? a) ja · b) nein · c) unbekannt | a |
| 1.3 | Falls nein: Wird die Lizenz gekauft? a) ja · b) nein, dann endet das Vorhaben · c) erst Preis erfragen | – (entfällt) |
| 1.4 | Welche Verbindung? a) Bluetooth direkt zum Toughpad · b) USB-Kabel · c) Funkgriff/Bridge (Gerät nennen) | a |
| 1.5 | Welches Prisma beim Einmannbetrieb? a) 360° (GRZ4/MPR122) · b) Rundprisma · c) beide | a |
| 1.6 | Wer bedient? a) allein am Prisma mit Toughpad (Robotik) · b) zu zweit, Toughpad am Instrument · c) beides | a |
| 1.7 | Soll die Zielverfolgung auch für andere Geräte gelten (TPS1200 mit ATR/LOCK, TS16 …)? Welche? | vorerst nicht |
| 1.8 | Ist ein anderes ATR-Gerät zum Testen vorhanden, falls das iCR70 fehlt? Welches? | – (entfällt) |
| 1.9 | Einsatz: a) Bau/Absteckung · b) auch Kataster und Gutachten · c) nur Aufnahme | a, b, c |

> Von 1.2 hängt alles Weitere ab: Ohne GeoCOM sind die Teile 4 bis 8 gegenstandslos.

---

## 2. Bereits vorhanden – Teile des Konzepts, die entfallen können

| Nr | Teil (Kap.) | Stand im Programm | Vorschlag | Antwort |
|---|---|---|---|---|
| 2.1 | Elektronische Libelle (8.6) | fertig (`gui/libelle.rs`), am iCR70 nur zu prüfen | V | (Vorschlag) |
| 2.2 | Serielle Verbindung in eigenem Thread (5) | fertig (`verbindung.rs`) | V | (Vorschlag) |
| 2.3 | Einzelmessung mit Prisma, ppm, Neigung (Phase 2) | fertig (`messablauf.rs`) | V | (Vorschlag) |
| 2.4 | Positionieren (Phase 2) | „Anfahren“ vorhanden, jedoch über RPC 6007 statt 9027 → Frage 3.4 | V | (Vorschlag) |
| 2.5 | Soll-Ist-Anzeige der Absteckung (Phase 5) | fertig; es fehlt nur die laufende Anzeige → 6.1 | V | (Vorschlag) |
| 2.6 | Stationierung mit Ausgleichung (Phase 6) | fertig; es fehlt nur die automatische Anzielung → 7.1 | V | (Vorschlag) |
| 2.7 | Orientierungskontrolle auf einen Anschlusspunkt | fertig, manuell; automatisch → 7.3 | V | (Vorschlag) |
| 2.8 | Annäherungston (8.7) | für GNSS fertig, für Tachymeter zu übernehmen → 6.4 | V | (Vorschlag) |
| 2.9 | Rohdatenprinzip, Koordinaten rechnet das Feldbuch (5.3) | fertig | V | (Vorschlag) |
| 2.10 | Zielsprache/Framework festlegen (12) | entschieden: Rust | V | (Vorschlag) |

---

## 3. Voraussetzungen im Programm

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 3.1 | **Antworten eindeutig ihrem Befehl zuordnen (audit.md K1, offen).** Heute gilt der zuletzt gesendete Befehl als Kontext. Bei laufendem Tracking können dadurch Werte falsch zugeordnet werden. Umfang: a) nur für die Zielverfolgung · b) für alle GeoCOM-Abläufe · c) weglassen | b | a |
| 3.2 | Genau ein offener Befehl, Zeitlimit je Befehl (Suche bis 60 s; heute einheitlich 10 s, beim Anfahren 30 s) | A | (Vorschlag) |
| 3.3 | Fehlercodes für ATR, LOCK und Motor im Klartext (heute fehlen sie in `return_code_text`) | A | (Vorschlag) |
| 3.4 | Anfahren auf `AUT_MakePositioning` (9027) umstellen: a) nur iCR70/ATR-Geräte · b) alle GeoCOM-Geräte · c) bei 6007 bleiben | a | a |
| 3.5 | Eigenes Gerätemodell „Leica iCON iCR70“ in der Auswahlliste; ATR/LOCK-Knöpfe nur bei geeigneten Geräten | A | A |
| 3.6 | Beim Verbinden prüfen, ob ATR und LOCK vorhanden sind, statt sich auf das gewählte Modell zu verlassen | A | A |
| 3.7 | Seriennummer und Firmware beim Verbinden lesen | A | A |
| 3.8 | Allgemeines Trait `Instrument` für beliebige Hersteller (5.1). Bisher wird nur GeoCOM gebraucht | V | V |
| 3.9 | Vollständiger Umbau auf einen neuen `InstrumentService` (5). Die vorhandenen Abläufe in `gui/geraet.rs` lassen sich erweitern | V | A |
| 3.10 | Simuliertes Gerät (Mock) für Entwicklung und Tests ohne Hardware | A | A |
| 3.11 | Automatisch neu verbinden nach Bluetooth-Abbruch. a) ja, Zielverfolgung danach wieder aufnehmen · b) ja, danach im Ruhezustand bleiben · c) nein | b | a und b → 12.1 |
| 3.12 | Heartbeat alle 2–5 s im Ruhezustand. Ein stiller Verbindungsabbruch fällt sonst erst bei der nächsten Messung auf | A | A |
| 3.13 | TCP-Verbindung zu einer Bridge | V | V |

**Beim Abgleich aufgefallen – Fehler, die vor Phase 1 zu klären sind:**

- **RPC-Nummer `AUT_PS_SetRange`** (Kap. 3.1): Dort steht 9044, nach meiner Kenntnis ist es **9047**. Gegen das Manual prüfen.
- **`TMC_GetFullMeas` (2167):** Der Parser in `geocom.rs` liest die Strecke aus Wert 5. Nach meiner Kenntnis
  stehen dort die Längsneigung und die **Strecke erst in Wert 7**. Der Befehl wird im Messablauf bisher nicht
  benutzt; das Konzept sieht ihn aber für die Endmessung vor. Zu 2167 fehlt zudem die Angabe, dass die Antwort
  **keinen** absoluten Zeitstempel enthält, sondern nur Gerätezeit in ms.
- **`MOT_MoveAngle` (6007)** steht nicht in der RPC-Liste des Konzepts. Ob das iCR70 ihn kennt, ist zu prüfen.

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 3.14 | Den Parser 2167 gegen das Manual prüfen und ggf. korrigieren | A | (Vorschlag) |

---

## 4. Zielverfolgung (Kernfunktion)

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 4.1 | ATR-Feinanzielung auf Knopfdruck | A | A |
| 4.2 | ATR vor jeder Messung automatisch: a) immer · b) schaltbar · c) nein | b | b |
| 4.3 | LOCK ein/aus (Einrasten und Verfolgen) | A | A |
| 4.4 | Suche im Fenster um die aktuelle Richtung | A | A |
| 4.5 | SpeedSearch-Rundumsuche (Befehlsumfang am iCR70 ungeklärt) | A, nach Test | A |
| 4.6 | Suchfenster auf die Sollposition ausrichten (8.5) | A | (Vorschlag) |
| 4.7 | Nach Zielverlust: a) automatisch Fenstersuche, dann Rundumsuche · b) automatisch nur Fenstersuche, Rundumsuche auf Knopfdruck · c) alles auf Knopfdruck | b | a |
| 4.8 | Wartezeit auf das Wiederauftauchen des Ziels: a) 2 s · b) 5 s · c) einstellbar, Vorgabe 3 s | c | b |
| 4.9 | Laufende Suche/Drehung jederzeit abbrechen (Knopf „Stopp“) | A | V → 12.2 |
| 4.10 | Schutz vor Zielverwechslung: Sprung nach neuem Einrasten erkennen (8.4) | A | V → 12.3 |
| 4.11 | Reaktion auf einen Sprung: a) nur Warnung · b) Messung erst nach Bestätigung · c) sperren bis Kontrollmessung | b | – (entfällt) |
| 4.12 | Grenzwert für den Sprung: a) Strecke/Höhe 1,0 m / 0,5 m · b) aus Zeit seit Verlust und 2 m/s Gehgeschwindigkeit berechnet · c) eigene Werte eintragen | b | – (entfällt) |
| 4.13 | Im reflektorlosen Modus LOCK automatisch ausschalten | A | A |
| 4.14 | Joystick: Instrument vom Toughpad aus drehen (8.9) | S | A, virtueller Joystick |
| 4.15 | Anzeige des LOCK-Zustands: a) nur DXF-Viewer · b) DXF-Viewer und Absteckfenster · c) zusätzlich Messgerät-Kommunikation | c | c |

---

## 5. Messen bei eingerastetem Ziel

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 5.1 | Live-Position des Prismas im DXF-Viewer (wie bei GNSS) | A | A |
| 5.2 | Wiederholrate: a) 5–10 Hz · b) so schnell das Gerät antwortet, höchstens 5 Hz · c) 1–2 Hz (Akku schonen). Mit Bluetooth ist a) ungewiss | b | b |
| 5.3 | Gespeichert wird nur eine Standardmessung, nie ein Trackingwert | A | A |
| 5.4 | Speichern nur bei LOCKED_IN, nicht bei PREDICTION | A | A |
| 5.5 | Automatisches Speichern bei Stillstand (4.1) | S | V |
| 5.6 | Schwellen dafür: a) 1 s, 3 mm Lage, 5 mm Höhe fest · b) in den Rechenparametern einstellbar, mit a) als Vorgabe | b | b |
| 5.7 | Auslösen der Messung von Hand prüft den Stillstand: a) Warnung · b) Messung wartet auf Stillstand · c) keine Prüfung | a | b, wählbar in Rechenparametern |
| 5.8 | Mehrfachmessung mit Mittelbildung je Punkt: a) nein · b) wählbare Anzahl | S | b, wählbar in Rechenparametern |
| 5.9 | Messtaste (A-Taste) wirkt auch bei LOCK wie „Messen“ | A | A |
| 5.10 | Linienaufnahme: automatisch alle x m oder x s. Trackingwerte sind dafür zu speichern (Widerspruch zu 5.3), als solche gekennzeichnet | V | V |

---

## 6. Absteckung

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 6.1 | Laufende Soll-Ist-Anzeige im Absteckfenster (Dauermessung, in Absteckung.md auf „später“ gesetzt) | A | A |
| 6.2 | Instrument fährt nach der Punktwahl automatisch auf die Sollrichtung: a) immer · b) schaltbar · c) nur per Knopf. Achtung: Ein eingerastetes Ziel geht dabei verloren | c | b |
| 6.3 | Blickrichtung der Anweisungen bei Einmannbetrieb. Entschieden ist bisher „vom Instrument aus“ (A2): a) beibehalten · b) bei LOCK aus Sicht des Reflektorträgers · c) umschaltbar | c | a |
| 6.4 | Annäherungston am Toughpad wie bei GNSS | A | A |
| 6.5 | Ton zusätzlich am Instrument (`BMM_BeepAlarm`). Belegt die Schnittstelle, am Prisma kaum hörbar | V | V |
| 6.6 | Laufende Anzeige auch in der Gebäudeabsteckung (`gui/absteckung`) oder nur im DXF-Viewer: a) beide · b) nur DXF-Viewer | b | a |
| 6.7 | Vor „Abgesteckt“ zwingend Standardmessung | A | A |

---

## 7. Stationierung und Kontrolle

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 7.1 | Automatische Anzielung weiterer Anschlusspunkte, sobald zwei gemessen sind (8.1) | A | S |
| 7.2 | Messung in zwei Lagen (heute nicht vorhanden): a) nein · b) nur Stationierung · c) Stationierung und Kontrollpunkte | b, später | S |
| 7.3 | Kontrollpunkt automatisch anzielen (8.2): a) auf Knopfdruck · b) alle x Minuten mit Nachfrage · c) vor jeder Endmessung. Voraussetzung ist ein fest aufgestelltes Prisma | a | S |
| 7.4 | Neigungsänderung überwachen | A | S |
| 7.5 | Bei Überschreitung: a) Warnung · b) Messen sperren bis Kontrolle | a | S |
| 7.6 | Grenzwerte: Kontrollpunkt __ mm, Neigung __ mgon (Vorgabe 10 mm / 8 mgon, einstellbar) | Vorgabe | S |
| 7.7 | Automatische Satzmessung mit Satzmittel und Protokoll (8.3) | S | S |
| 7.8 | Kalibrierdatum des Instruments und der ATR führen, Warnung bei Ablauf (9.6) | S | S |
| 7.9 | Feldprüfung nach DIN ISO 17123-3/-4 im Feldbuch (9.16) | V (bei 1.9 b: S) | S |

---

## 8. Protokoll und Daten (Kap. 6)

Zeit, EDM-Modus, Prisma, ppm, Druck, Temperatur, Neigungen und Rohantworten sind bereits im Messprotokoll.

| Nr | Neu zu speichern | Vorschlag | Antwort |
|---|---|---|---|
| 8.1 | ATR-korrigiert ja/nein | A | V |
| 8.2 | LOCK-Status bei der Messung | A | A |
| 8.3 | Streuung bei Stillstand | nur mit 5.5 | V |
| 8.4 | Seriennummer und Firmware (einmal je Verbindung im Ereignis GERAET) | A | A |
| 8.5 | Rückgabecodes als eigene Spalten. Sie stehen schon in „Roh“ | V | V |
| 8.6 | Lage I/II. Ergibt sich aus V | V | V (vorerst) |
| 8.7 | Gerätezeit zusätzlich zur Rechnerzeit (9.13) | V | V |
| 8.8 | UTC statt Ortszeit. Würde das Protokollformat ändern | V | V |
| 8.9 | Neue Ereignisse: Ziel verloren/gefunden, Sprungwarnung, Kontrolle | A | V |
| 8.10 | Vollständiges GeoCOM-Rohprotokoll je Projekt. Heute nur je Benutzer, bei 2 MB überschrieben: a) alles · b) nur bei Messungen, ohne Tracking · c) nein | b | a, eigene Datei |
| 8.11 | Hash über das Rohprotokoll. Ohne externe Hinterlegung belegt er nur, dass die Datei zum Hash passt | V (bei 1.9 b: A) | V |
| 8.12 | Sitzung abspielen (8.11 des Konzepts): a) nur als Testhilfe (mit 3.10) · b) als Programmfunktion · c) nein | a | b |

---

## 9. Sonstige Ideen und Risiken (Kap. 8 und 9)

| Nr | Teil | Vorschlag | Antwort |
|---|---|---|---|
| 9.1 | Akkuanzeige mit Warnung (8.10) | A | A |
| 9.2 | Temperaturüberwachung des Geräts (8.10) | V | V |
| 9.3 | Suchrichtung aus GNSS (8.8). Verlangt GNSS und Tachymeter gleichzeitig am Toughpad | V | V (vorerst) |
| 9.4 | Gemeinsamer Punktbestand Tachymeter/GNSS (8.8). Verweis auf GNSS.md 12.5, dort behandeln | V | A (laut GNSS.md bereits umgesetzt) |
| 9.5 | AP20 AutoPole (9.12), proprietär | V | V |
| 9.6 | LOC8: a) Hinweistext bei Sperre · b) weglassen, da kein eindeutiger Fehlercode bekannt ist | b | b |
| 9.7 | Laserpointer beim Verbinden und Trennen ausschalten (9.9) | A | V |
| 9.8 | Warnhinweis zur Laserklasse 3R, einmalig je Gerät | A | V |
| 9.9 | Tracking nach Untätigkeit anhalten (9.17): a) nein · b) nach 5 min, LOCK bleibt an | b | b |
| 9.10 | Hinweis „iCON build muss beendet sein“ bei Verbindungsfehler (9.3) | A | A |
| 9.11 | 360°-Prisma als eigener Prismentyp mit Konstante; Warnung bei Grenzpunkten (9.5): a) nur Prismentyp · b) mit Warnung | a | b → 12.4 |
| 9.12 | Setup Pilot nachbilden (9.4) über 7.1 und 7.3 hinaus | V | A → 12.5 |

---

## 10. Vorgehen

| Nr | Frage | Vorschlag | Antwort |
|---|---|---|---|
| 10.1 | Anfrage an Leica (Kap. 2): a) du schreibst · b) ich entwerfe den Text · c) nicht nötig | b | c |
| 10.2 | Handtest (Phase 0): a) mit PuTTY · b) in der vorhandenen Messgerät-Kommunikation · c) als Knopf „ATR/LOCK-Test“ mit automatischem Bericht | c | c |
| 10.3 | Beginn der Programmierung: a) erst nach bestandenem Handtest · b) 3.1 bis 3.3 sofort, Rest nach Handtest · c) alles sofort gegen das simulierte Gerät | b | c |
| 10.4 | Auslieferung: a) schrittweise je Stufe · b) erst komplett | a | b |
| 10.5 | Testplan Kap. 10: a) vollständig · b) gekürzt: Verbindung 10×, Lock-Test, Genauigkeit, Störziel | b | b |
| 10.6 | Abnahmekriterium „Relock < 5 s“: a) beibehalten · b) nur messen und dokumentieren (hängt vom Gerät ab) | b | b |

**Vorgeschlagene Reihenfolge**, wenn die Vorschläge gelten:

1. Klären: Teil 1, Leica-Anfrage, Handtest (10.1, 10.2)
2. Grundlage: 3.1–3.3, 3.10, 3.14 (unabhängig vom iCR70 nützlich)
3. Gerät iCR70, ATR und LOCK: übrige Punkte aus Teil 3, Teil 4
4. Messen und laufende Absteckung: Teile 5, 6, 8
5. Automatische Anzielung und Kontrolle: Teil 7
6. Feldtest

---

## 11. Platz für Anmerkungen

-

---

## 12. Offene Punkte nach den Antworten (29.11.2026)

| Nr | Widerspruch oder Lücke | Vorschlag | Antwort |
|---|---|---|---|
| 12.1 | 3.11: a (Verfolgung wieder aufnehmen) und b (Ruhezustand) schließen sich aus | in den Rechenparametern wählbar, Vorgabe: Verfolgung wieder aufnehmen | nach Vorschlag |
| 12.2 | 4.9 = V: Die Rundumsuche (4.7 a) startet selbsttätig und kann lange laufen (Zeitlimit 60 s). Ohne Stopp ist sie nicht abzubrechen. Der Joystick (4.14) braucht ohnehin einen Halt beim Loslassen und bei Verbindungsabbruch | Stopp-Knopf doch ausführen | nach Vorschlag |
| 12.3 | 4.10 = V: Mit 4.7 a kann das Instrument nach Zielverlust auf einen fremden Reflektor einrasten, und die Messung wird ohne Hinweis gespeichert (1.9: auch Kataster und Gutachten) | nur Warnung in der Statuszeile, abschaltbar | nach Vorschlag |
| 12.4 | 9.11 b: Woran ist ein Grenzpunkt zu erkennen? Da nur das 360°-Prisma benutzt wird (1.5), käme die Warnung bei jedem Grenzpunkt | Liste von Punktcodes in den Rechenparametern, Warnung einmal je Aufstellung. Codes: __ | nach Vorschlag, Liste vorerst leer (Warnung aus) |
| 12.5 | 9.12 = A (Setup Pilot nachbilden) setzt 7.1 und 7.3 voraus, Teil 7 ist zurückgestellt | zusammen mit Teil 7 zurückstellen | nach Vorschlag |

**Auslegung der übrigen Antworten:**

- **3.1 a mit 3.9:** Der neue `InstrumentService` bedient nur das iCR70 (passt zu 1.7 und 3.4 a). TS06, TPS300, TPS1200 und die übrigen Geräte behalten den heutigen Ablauf.
- **5.5 mit 5.6:** Die Schwellen aus 5.6 gelten für das Warten auf Stillstand (5.7 b).
- **6.2 b:** Beim automatischen Anfahren wird LOCK gelöst und das Ziel danach im Suchfenster um die Sollposition (4.6) neu gesucht.
- **8.2:** Der LOCK-Status wird eine neue Spalte im Messprotokoll. Ältere Projekte bleiben lesbar.
- **8.10 a:** Eine Datei je Projekt mit dem gesamten Datenverkehr einschließlich Tracking, ohne Überschreiben.
- **10.1 c mit 3.14:** Ohne Anfrage an Leica werden ungeklärte Befehle durch den Bericht des ATR/LOCK-Tests (10.2 c) geprüft.
- **10.3 c mit 10.4 b:** Entwicklung gegen das simulierte Gerät, Auslieferung erst komplett. Der Handtest am iCR70 liegt trotzdem vor der Auslieferung.

---

## 13. Umsetzung (29.11.2026, noch nicht am iCR70 geprüft)

| Teil | Datei |
|---|---|
| Dienst, Zustandsautomat, ATR/LOCK-Test | `src/tachymeter/robotik/dienst.rs` |
| Befehle und Fehlertexte, Transport, Stillstand | `robotik/rpc.rs`, `leitung.rs`, `stillstand.rs` |
| Rohprotokoll `{Projekt}-GeoCOM.log` | `robotik/rohlog.rs` |
| Simuliertes Gerät (Start mit `--icr70-simulation`, Modell iCR70, COM-Port beliebig) | `robotik/simulation.rs` |
| Anschluss an die Oberfläche | `src/gui/geraet.rs` |
| Leiste, Joystick, Grenzpunktwarnung, Sitzungswiedergabe | `src/gui/robotik.rs` |
| Laufende Absteckung | `src/gui/dxf_viewer/absteckung.rs`, `src/gui/absteckung/gemeinsam.rs`, `schnurgeruest.rs` |
| Vorgaben | Rechenparameter, Bereich „Zielverfolgung (Leica iCR70)“ |
| Spalte LOCK im Messprotokoll (ältere Dateien: im Text) | `src/daten/messprotokoll.rs` |

**Nicht umgesetzt:** Teil 7 und 9.12 (zurückgestellt). Der Parser für `TMC_GetFullMeas` (3.14) bleibt
unverändert, bis der ATR/LOCK-Test zeigt, wo die Strecke steht; der Dienst benutzt den Befehl nicht.
