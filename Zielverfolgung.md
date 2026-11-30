# Feldbuch-NT – Anbindung Leica iCON iCR70: LOCK & automatische Zielverfolgung

Stand: 29.11.2026 · Status: Konzept / Umsetzungsvorlage · Autor: J. Gerner (mit Claude)

> **Begriffsklärung „LOC"**
> - **LOCK** (Prism Lock) = automatische Zielverfolgung des Prismas per ATR → **Gegenstand dieses Konzepts.**
> - **LOC8** (Lock & Locate) = Leicas Diebstahlschutz-/Ortungsmodul (Mobilfunk, App/Web-Portal). Keine öffentliche Schnittstelle bekannt → **nicht integrierbar**, nur indirekt berücksichtigt (Kap. 9).

---

## 1. Ausgangslage – Fakten zum iCR70

| Merkmal | Wert / Aussage | Quelle |
|---|---|---|
| Gerätetyp | Motorisierte Bau-Totalstation (Mid-Range), Einmann-Absteckung | Leica Datenblatt |
| Winkelgenauigkeit | 2" (0,6 mgon) oder 5" (1,5 mgon) | Datenblatt |
| Zielerfassung | **ATR** (nicht ATRplus wie iCR80) + **SpeedSearch** (nicht PowerSearch) | Datenblatt, Produktseite |
| ATR-/Lock-Reichweite | Rundprisma (GPR1/GPH1P) 1000 m / 800 m; 360°-Prisma (GRZ4/MPR122) 800 m / 600 m | Datenblatt |
| Kommunikation | Langreichweiten-Bluetooth (LRBT, bis 400 m), Funkgriff (CCD18/CTR), USB-Kabel | Produktseite, Lieferumfang |
| Bedienung am Gerät | Nur 4-Tasten-Feld, kein Display → Steuerung immer vom Controller | Produktseite |
| Feldsoftware Leica | iCON build auf Controller (CC80/CC170/CS30) | Datenblatt |
| Fremdsoftware | Über **GeoCOM**; bei iCR80 ist der GeoCOM-Modus eine **kostenpflichtige Option** (für iCR70 analog anzunehmen) | Autodesk-Forum, Carlson-Doku |
| Zubehör | AP20 AutoPole kompatibel; LOC8 integrierbar | Produktseite, LOC8-Seite |
| Lasersicherheit | EDM reflektorlos/Laserpointer Klasse 3R; ATR & SpeedSearch Klasse 1 | User Manual |

**Hardware-Annahme (zu verifizieren):** Die Kombination ATR + SpeedSearch entspricht der Leica TS13. Das iCR70 dürfte daher den GeoCOM-Befehlssatz der TPS1200/Viva/Captivate-Generation verstehen. Abweichungen (v. a. SpeedSearch statt PowerSearch) sind **am Gerät zu testen** (Kap. 7, Phase 0).

---

## 2. Kernvoraussetzung: GeoCOM-Freischaltung

Ohne GeoCOM-Lizenz kein Fernsteuern durch Feldbuch-NT.

1. Am iCR70 prüfen, ob die GeoCOM-Option aktiv ist (über iCON: *Sensor Utilities → Lizenzen*).
2. Fehlt sie: Lizenzschlüssel bei Leica/Händler bestellen. Der Schlüssel ist an die Seriennummer gebunden und nicht übertragbar.
3. GeoCOM-Modus auf den gewünschten Port legen (Bluetooth/LRBT bzw. Funkgriff).
4. Funktionstest: `COM_NullProc` → `AUS_SetUserLockState(1)` → `AUT_LockIn`. Kommt `RC_NOT_IMPL` oder ein Lizenzfehler zurück, fehlt die Robotik-Freischaltung.

**Offene Frage an Leica (schriftlich stellen):**
- Welche GeoCOM-Version/welcher Befehlsumfang ist auf dem iCR70 implementiert?
- Gibt es ein offizielles GeoCOM-Reference-Manual für iCON-Sensoren?
- Werden `AUT_PS_*` (PowerSearch) auf SpeedSearch abgebildet, oder gibt es eigene RPCs?
- Läuft LRBT als normales SPP (serielles Bluetooth-Profil), oder braucht es einen LRBT-fähigen Controller/Bridge?

---

## 3. Protokoll GeoCOM (ASCII) – Grundlagen

```
Request : %R1Q,<RPC>:<p1>,<p2>,...\r\n
Response: %R1P,0,0:<RC>,<v1>,<v2>,...\r\n
```

- **Synchron:** Pro Verbindung genau ein offener Request. Keine parallelen Aufrufe → Befehlsqueue.
- **Winkel in Radiant**, Distanzen in m. Umrechnung in gon im Feldbuch (`gon = rad · 200/π`).
- **Return-Codes (RC) zwingend auswerten**, z. B. `0 = RC_OK`, `AUT_RC_NO_TARGET`, `AUT_RC_MULTIPLE_TARGETS`, `TMC_ACCURACY_GUARANTEE`, `TMC_ANGLE_OK` (Winkel ok, keine Distanz), `TMC_BUSY`.
- Robuste Implementierung: Zeilenpuffer, Timeout je RPC (Suchvorgänge bis 30–60 s!), Prüfsumme/Plausibilität, Wiederaufnahme nach Verbindungsabbruch.

### 3.1 Relevante RPCs (Nummern gegen das Manual verifizieren)

| Zweck | GeoCOM-Funktion | RPC |
|---|---|---|
| Verbindungstest | COM_NullProc | 0 |
| Firmware | COM_GetSWVersion | 110 |
| Geräte-Nr./-Name | CSV_GetInstrumentNo / CSV_GetInstrumentName | 5003 / 5004 |
| Akku | CSV_CheckPower | 5039 |
| ATR ein/aus | AUS_SetUserAtrState / Get… | 18005 / 18006 |
| **LOCK-Modus ein/aus** | **AUS_SetUserLockState / Get…** | **18007 / 18008** |
| **Auf Prisma einrasten** | **AUT_LockIn** | **9013** |
| **Lock-Status** | **MOT_ReadLockStatus** (LOCKED_OUT / LOCKED_IN / PREDICTION) | 6021 |
| Feinanzielung | AUT_FineAdjust | 9037 |
| Positionieren | AUT_MakePositioning | 9027 |
| Suche im Fenster | AUT_Search / AUT_SetSearchArea | 9029 / 9043 |
| Rundumsuche | AUT_PS_SearchNext / AUT_PS_SetRange / AUT_PS_EnableRange / AUT_PS_SearchWindow | 9051 / 9044 / 9048 / 9052 |
| Lage wechseln | AUT_ChangeFace | 9028 |
| Messprogramm (Tracking) | BAP_SetMeasPrg | 17019 |
| Prismentyp | BAP_SetPrismType / BAP_SetTargetType | 17008 / 17021 |
| EDM-Modus | TMC_SetEdmMode | 2020 |
| Messung auslösen | TMC_DoMeasure | 2008 |
| Hz/V/S lesen | TMC_GetSimpleMea | 2108 |
| Vollmessung (inkl. Zeitstempel, Neigung) | TMC_GetFullMeas | 2167 |
| Winkel + Neigung | TMC_GetAngle (Kompensator) | 2003 |
| Atmosphäre | TMC_SetAtmCorr / TMC_SetAtmPpm | 2028 / 2148 |
| Prismenkonstante | TMC_SetPrismCorr | 2024 |
| Motor manuell | MOT_StartController / MOT_SetVelocity / MOT_StopController | 6001 / 6004 / 6002 |
| Signalton | BMM_BeepAlarm | 11004 |

### 3.2 Wichtige Semantik (aus der GeoCOM-Doku)
- `AUS_SetUserLockState(1)` setzt **nur den Modus**. Das Gerät ist damit **noch nicht** eingerastet.
- `AUT_LockIn` setzt LOCK-Modus **und** eine erfolgreiche Feinanzielung voraus.
- Wird ATR eingeschaltet, während LOCK aktiv ist, fällt das Gerät auf ATR zurück. ATR ausschalten lässt LOCK unverändert.
- `MOT_PREDICTION` = Ziel verloren, Instrument extrapoliert die Bewegung → Zeitfenster für Wiederaufschaltung.

---

## 4. Ablauf LOCK / Zielverfolgung (Zustandsautomat)

```
            ┌─────────────┐
            │ DISCONNECTED│◄───────────── Verbindungsabbruch (jederzeit)
            └──────┬──────┘
                   │ connect + NullProc + Lizenzcheck
            ┌──────▼──────┐
            │   IDLE      │  ATR aus, LOCK aus
            └──────┬──────┘
                   │ Benutzer: "Prisma suchen"
            ┌──────▼──────┐   AUT_PS_SearchNext / AUT_Search
            │  SEARCHING  │──────────────────────────► kein Ziel → IDLE (Meldung)
            └──────┬──────┘
                   │ Ziel im ATR-Feld → AUT_FineAdjust
            ┌──────▼──────┐
            │  AIMED      │  RC_OK, Plausibilitätscheck Distanz/Prisma
            └──────┬──────┘
                   │ AUS_SetUserLockState(1) + AUT_LockIn
                   │ BAP_SetMeasPrg(Tracking) + TMC_DoMeasure(TRK)
            ┌──────▼──────┐
            │  LOCKED     │  Polling TMC_GetSimpleMea (5–10 Hz), Lock-Status
            └──┬───────┬──┘
   Lock verloren│       │Benutzer "Speichern" / Auto-Store
   (PREDICTION) │       └──► MEASURE_FINAL (Präzisionsmessung) → LOCKED
            ┌───▼─────────┐
            │  RELOCK     │  max. n s Prediction abwarten,
            │             │  dann AUT_Search im Fenster um letzte Position,
            │             │  dann SpeedSearch 360°
            └───┬─────────┘
                │ Erfolg → LOCKED / Misserfolg → IDLE + akustische Warnung
```

### 4.1 Messbetrieb im Lock
- **Tracking-Daten** (Absteckführung, Live-Position): `TMC_GetSimpleMea` mit kurzer Wartezeit, 5–10 Hz. Diese Werte **nicht** als Endmessung speichern.
- **Endmessung beim Speichern:** Tracking stoppen → Standard-/Präzisionsmessung (`TMC_DoMeasure` Default-Distanz) → `TMC_GetFullMeas` → danach Tracking wieder starten.
- **Auto-Store bei Stillstand (Vorschlag):** Speichern erst, wenn über N Messungen (z. B. 1 s) Streuung < Schwelle (z. B. 3 mm Lage, 5 mm Höhe). Das verhindert Messungen am noch schwankenden Lotstab.

### 4.2 Zeitversatz Winkel/Distanz
Bei bewegtem Prisma werden Winkel und Strecke nicht exakt gleichzeitig gemessen. Folge: Lagefehler ≈ Geschwindigkeit × Zeitversatz. Für die Absteckführung tolerierbar, für gespeicherte Punkte nicht → immer Stillstandsmessung (siehe 4.1).

---

## 5. Software-Architektur (Vorschlag für Feldbuch-NT)

```
┌──────────────────────────────────────────────────────────────┐
│ UI (Feldbuch-NT)                                             │
│  Lock-Statusanzeige · Absteckführung · Libelle · Akku · Log  │
└───────────────▲──────────────────────────────┬───────────────┘
                │ Events (State, Messwerte)    │ Kommandos
┌───────────────┴──────────────────────────────▼───────────────┐
│ InstrumentService (eigener Thread/Task, Zustandsautomat)     │
│  - Befehlsqueue (genau 1 offener Request)                    │
│  - Heartbeat (NullProc alle 2–5 s wenn idle)                 │
│  - Relock-Logik, Plausibilität, Auto-Store                   │
└───────────────▲──────────────────────────────┬───────────────┘
                │                              │
┌───────────────┴──────────────────────────────▼───────────────┐
│ GeoCOM-Protokollschicht (Request bauen, Response parsen, RC) │
└───────────────▲──────────────────────────────┬───────────────┘
┌───────────────┴──────────────────────────────▼───────────────┐
│ Transport: Bluetooth-SPP · USB-Seriell · TCP (Bridge) · Mock │
└──────────────────────────────────────────────────────────────┘
```

**Grundsätze**
1. **Trait/Interface `Instrument`** mit generischen Methoden (`search()`, `lock()`, `measure()`, `stream()`). GeoCOM ist nur eine Implementierung. Dadurch lassen sich später TS16, TS13 oder Fremdgeräte anbinden.
2. **Mock-/Replay-Transport:** Aufgezeichnete GeoCOM-Sitzungen abspielen. So ist die Entwicklung ohne Gerät möglich, und Tests sind reproduzierbar.
3. **Rohdatenprinzip:** Instrumentenintern Station auf (0,0,0) / Orientierung 0 belassen. Feldbuch speichert **Hz, V, S, Neigungen, Zeit, RC** und rechnet Koordinaten selbst. So bleibt die Rechnung nachvollziehbar und unabhängig vom Gerätezustand.
4. **Kein Blockieren der UI:** Suchläufe dauern Sekunden; immer asynchron mit Abbruchmöglichkeit (`MOT_StopController`, Abbruch-RPC).

---

## 6. Datenmodell-Erweiterungen

Pro Messung zusätzlich speichern:

| Feld | Zweck |
|---|---|
| `zeit_utc` | Zeitstempel (Gerät + Controller) |
| `rc_winkel`, `rc_distanz` | Qualitätsnachweis |
| `atr_korrigiert` (bool) | `TMC_IfDataAzeCorrError` |
| `neigung_laengs`, `neigung_quer` | Kompensatorwerte |
| `messmodus` | Standard / Tracking / Präzise / reflektorlos |
| `prismentyp`, `prismenkonstante` | Rundprisma vs. 360° |
| `lage` | I/II |
| `lock_status` | LOCKED_IN / PREDICTION |
| `stillstand_sigma` | Streuung bei Auto-Store |
| `instrument_sn`, `firmware` | Gerätezuordnung |
| `atm_ppm`, `temp`, `druck` | Atmosphärische Korrektur |

Zusätzlich: **unverändertes GeoCOM-Rohprotokoll** pro Auftrag (Textdatei, mit Hash). Gerade für Gutachten ist das ein lückenloser Nachweis.

---

## 7. Umsetzungsplan (Phasen)

| Phase | Inhalt | Abnahmekriterium |
|---|---|---|
| **0 – Machbarkeit** | GeoCOM-Lizenz prüfen; BT-Verbindung per Terminal (z. B. PuTTY/minicom); `NullProc`, `GetSWVersion`, `GetSimpleMea`, `LockIn` von Hand senden; Gerätereaktion protokollieren | Lock per Hand-Kommando funktioniert; RPC-Liste verifiziert |
| **1 – Protokollschicht** | Request/Response, RC-Tabelle, Timeouts, Mock-Transport, Unit-Tests mit aufgezeichneten Antworten | Alle RPCs aus 3.1 gekapselt und getestet |
| **2 – Grundsteuerung** | Verbinden, Positionieren, Feinanzielen, Einzelmessung, Akku/Neigung anzeigen | Messung eines Punktes aus dem Feldbuch |
| **3 – Suche & LOCK** | Zustandsautomat aus Kap. 4, Lock-Anzeige, Relock | Lock hält beim Gehen; Relock nach Sichtunterbrechung < 5 s |
| **4 – Messbetrieb im Lock** | Live-Tracking, Endmessung, Auto-Store bei Stillstand | Wiederholmessung: Streuung im Rahmen der Herstellerangabe |
| **5 – Absteckführung** | Soll-Ist-Differenzen live (vor/zurück, links/rechts, Höhe), Akustiksignale | Absteckung eines Testfelds |
| **6 – Stationierung** | Freie Stationierung mit automatischer Anzielung bekannter Punkte; Stationsüberwachung | Automatischer Satz auf 3 Anschlusspunkte |
| **7 – Feldtest & Doku** | Praxis unter realen Bedingungen (Sonne, Warnwesten, Glas, Regen) | Fehlerkatalog abgearbeitet |

---

## 8. Eigene Ideen / Erweiterungen

1. **Automatische freie Stationierung:** Anschlusspunkte einmal grob anzielen, danach automatisch beide Lagen per ATR messen (`AUT_MakePositioning` + `AUT_FineAdjust` + `AUT_ChangeFace`). Ergebnis: Ausgleichung mit Genauigkeitsmaßen, Protokoll ins Feldbuch.
2. **Stationsüberwachung (wie „Setup Pilot“):** Alle x Minuten oder vor jeder Endmessung einen Kontrollpunkt automatisch anzielen. Bei Abweichung > Schwelle oder Neigungsänderung > Schwelle (Kompensator) Warnung mit Sperre.
3. **Automatische Satzmessung / Mehrfachmessung** von Kontrollpunkten in beiden Lagen (Satzmessung im Feldbuch).
4. **Zielverwechslungs-Schutz:** Streckensprung > x m oder Höhensprung beim Relock → Messung als „unsicher“ markieren, Bestätigung anfordern. Das iCR70 hat nur ATR (nicht ATRplus) und reagiert deshalb empfindlicher auf Störreflexe (Warnwesten, Fahrzeuge, Glas, Leitpfosten).
5. **Suchfenster aus Soll-Koordinate:** Bei der Absteckung Hz/V zur Sollposition vorausberechnen und das Instrument vorpositionieren, bevor der Messgehilfe ankommt → schnellere Erfassung.
6. **Elektronische Libelle im Feldbuch** aus `TMC_GetAngle` (Längs-/Querneigung); Horizontieren ohne Display am Gerät.
7. **Akustische Führung** (Controller-Ton + `BMM_BeepAlarm`): Tonhöhe proportional zur Restabweichung → Abstecken ohne ständigen Blick aufs Display.
8. **GNSS-Hybrid** mit dem geplanten simpleRTK2B (Rust-RTK-Projekt): Grobposition des Rovers per GNSS → Suchrichtung für das Instrument vorgeben („GNSS-gestützte Suche“). Zusätzlich gemeinsamer Punktbestand TPS + GNSS.
9. **Fernbedienung per Joystick:** `MOT_StartController(OCONST)` + `MOT_SetVelocity` für manuelles Drehen vom Controller aus.
10. **Akku-/Temperatur-Monitoring** mit Warnung vor Abschaltung mitten in einer Satzmessung.
11. **Session-Replay:** Abspielen des Rohprotokolls zur Fehlersuche oder zum Nachweis im Gutachten.

---

## 9. Bisher nicht bedachte Punkte / Risiken

| # | Punkt | Bewertung / Maßnahme |
|---|---|---|
| 1 | **GeoCOM-Lizenz** fehlt oder kostet extra | Vor jeder Entwicklung klären (Phase 0) |
| 2 | **Bluetooth LRBT** ist evtl. kein Standard-SPP; Reichweite mit Standard-BT am Laptop/Tablet deutlich unter 400 m | Test; ggf. Funkgriff oder BT-Bridge (z. B. Intuicom) |
| 3 | **iCON build und Feldbuch-NT gleichzeitig** geht nicht – das Instrument kann nur von einem Master gesteuert werden | Port-/Modus-Umschaltung dokumentieren |
| 4 | **Automatische Aufstellung** (Setup Pilot) ist eine iCON-Funktion und über GeoCOM nicht verfügbar | Eigene Stationierung (Idee 1/2) |
| 5 | **360°-Prisma** (MPR122/GRZ4): orientierungsabhängiger Zentrierfehler im mm-Bereich; geringere Lock-Reichweite | Prismentyp + Konstante korrekt setzen; für Grenzpunkte Rundprisma |
| 6 | **ATR-Kollimationsfehler**: ATR-Kalibrierung muss aktuell sein, sonst systematische Hz/V-Fehler | Kalibrierdatum im Feldbuch führen; Prüfroutine |
| 7 | **Tracking-Genauigkeit** ist geringer als bei der Standardmessung | Endmessung immer im Standardmodus |
| 8 | **Störziele** (Warnwesten, Fahrzeugreflektoren, Fenster, Verkehrsschilder) | Plausibilitätsprüfung (Idee 4), Suchbereich einschränken |
| 9 | **Lasersicherheit Klasse 3R** (reflektorlos/Laserpointer) bei Fernsteuerung, wenn Personen im Strahl stehen | Laserpointer per Software standardmäßig aus; Warnhinweis |
| 10 | **Hitzeflimmern/Sonne direkt im Fernrohr** stört ATR | Fehlermeldung verständlich übersetzen (RC → Klartext) |
| 11 | **LOC8**: Ist das Gerät per LOC8 gesperrt, reagiert es nicht bzw. bricht ab | Klartext-Hinweis „Instrument evtl. gesperrt (LOC8) – Eigentümer kontaktieren“ |
| 12 | **AP20 AutoPole** (Neigung + TargetID) nutzt ein proprietäres Protokoll | Vorerst nicht einplanen; bei Leica nach SDK fragen |
| 13 | **Zeit- und Datumsbezug** (Controller vs. Instrument) | Beide speichern; NTP/GNSS-Zeit im Controller |
| 14 | **Firmware-Updates** können das GeoCOM-Verhalten ändern | Firmware-Version bei jeder Sitzung protokollieren; Regressionstest mit Mock |
| 15 | **Rechtliches**: GeoCOM-Doku ist teils lizenzpflichtig bzw. vertraulich | Nur offizielle Unterlagen verwenden; keine Fremd-SDKs ohne Lizenz |
| 16 | **Eignung für hoheitliche/gutachterliche Messungen**: iCR70 ist ein Baugerät; Kalibrier- und Prüfnachweise (z. B. Feldprüfung nach DIN ISO 17123-3/-4) | Prüfprotokolle ins Feldbuch integrieren |
| 17 | **Energie**: Dauer-Tracking und Bluetooth verkürzen die Akkulaufzeit spürbar | Tracking nur bei Bedarf; Idle-Modus |

---

## 10. Testplan (Auszug)

1. Verbindung: Auf-/Abbau 50× in Folge, BT-Abbruch provozieren → automatischer Reconnect.
2. Lock: Gehen mit 1 m/s, Sichtunterbrechung 1 s / 3 s / 10 s → Relock-Zeit messen.
3. Genauigkeit: 20 Wiederholmessungen auf Fixpunkt, Standard vs. Tracking → Streuung vergleichen.
4. Störziel: Warnweste in 2 m neben der Visur → wird Fehllock erkannt?
5. Grenzfälle: Steilvisur, kurze Distanz (< 2 m), große Distanz (> 300 m), Gegenlicht.

---

## 11. Quellen / Referenzen

- Leica iCON iCR70/iCR80 Datenblatt und Produktseite (leica-geosystems.com)
- Leica iCON iCR70 User Manual V1.0 (Laserklassen, Komponenten)
- Leica iCON Series Licence Activation Guide (Firmware/Lizenzen iCR70)
- Leica LOC8 Produktseite und Datenblatt
- GeoCOM Reference Manual TPS1100 / TPS1200 / FlexLine (Leica)
- GeoComPy (Python, Open Source) – Befehlsreferenz AUT/AUS/TMC/MOT: https://geocompy.readthedocs.io
- DMPACK GeoCOM API (Fortran/Lua): https://dabamos.de/dmpack
- Autodesk-Forum: GeoCOM-Modus beim iCR80 als Zusatzoption
- Carlson-Doku: Extended GeoCOM für Fremdsoftware bei Leica-Robotik

---

## 12. Nächste Schritte

- [ ] GeoCOM-Lizenzstatus des iCR70 prüfen
- [ ] Anfrage an Leica (Fragen aus Kap. 2) senden
- [ ] Phase 0: Handtest per Terminal, Rohprotokoll sichern
- [ ] Zielsprache/Framework der Instrumentenschicht festlegen (Feldbuch-NT-Codebasis)
- [ ] Mock-Transport aus den Phase-0-Mitschnitten erstellen