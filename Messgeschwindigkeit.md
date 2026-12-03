# Messgeschwindigkeit mit dem Leica iCR70: Untersuchung

Stand: 02.12.2026, Feldbuch-NT 0.12.2 · Nur Untersuchung, keine Änderung am Programm.

## Kurzfassung

- Bis 0.12.0 dauerte eine Messung etwa **1,4 bis 2,5 s**. Fast die ganze Zeit ist die Einzelmessung des
  Distanzmessers selbst (im Mittel 1,8 s).
- Mit der Dauermessung aus 0.12.1 sollte eine Messung theoretisch nur noch **0,4 bis 0,7 s** dauern. Am Gerät
  ist das nicht belegt: Das Rohprotokoll des Tests mit 0.12.1 liegt auf dem Tablet und war nicht auswertbar.
- Es gibt noch fünf Ansatzpunkte, die zusammen auf etwa **0,1 bis 0,2 s** führen sollten. Das wäre etwa so
  schnell wie iCON build.
- **Erster Schritt:** Mit 0.12.2 am Tablet messen und `Test5-GeoCOM.log` vom Tablet schicken. Erst damit ist zu
  sehen, wo die Zeit am Gerät wirklich bleibt (siehe Abschnitt 5).

## 1. Grundlage

Ausgewertet wurde `Feldbuchdaten\Test5\Test5-GeoCOM.log` vom 02.12.2026, 00:02 bis 00:46 Uhr. Das sind alle
Befehle mit Antwortzeit, über Bluetooth (COM6) am iCR70 mit Firmware 2.0.292. Messungen mit der Dauermessung
aus 0.12.1 sind darin **nicht** enthalten.

### Antwortzeiten je Befehl (Median, Anzahl in Klammern)

| Befehl | Zweck | Median | Bereich |
|---|---|---|---|
| 0 NullProc | Verbindungstest | 51 ms (378) | 11–152 ms |
| 2167 GetFullMeas | Winkel, Neigung, Strecke in einem | **45 ms** (10) | 40–55 ms |
| 2003 GetAngle1 | Winkel und Neigung | 84 ms (2623) | 29–149 ms |
| 2108 GetSimpleMea (200 ms) | laufender Wert | 123 ms (244) | 45–294 ms |
| 2107 GetAngle | Winkel | 187 ms (215) | 146–248 ms |
| 2008 DoMeasure 1,1 | Messung starten | 107 ms (26) | 86–159 ms |
| **2108 GetSimpleMea (5000 ms)** | **Ergebnis der Einzelmessung** | **1775 ms** (15) | 1034–4193 ms |
| 2029 / 2021 / 2023 | Atmosphäre / EDM-Programm / Prismenkonstante | 45 / 54 / 52 ms | |
| 11003 | Piepton | 47 ms (4) | |
| 17021 + 2020 + 2023 + 1004 | Gerät einrichten | zusammen ~ 310 ms | nur nach Änderungen |

**Was daraus folgt:**

- **Funkstrecke:** Ein Befehl braucht hin und zurück etwa 50 ms. Eine 9600-Baud-Grenze ist nicht zu
  erkennen: Die Antwort auf 2003 hat rund 150 Zeichen und käme bei 9600 Baud erst nach etwa 160 ms, sie kam aber
  im Mittel nach 84 ms. Eine höhere Baudrate bringt also nichts.
- **Laufende Messung:** Nach dem Start liefert sie etwa 1 s lang nur Winkel (GRC 1285). Danach kommt ungefähr
  alle 100 ms eine neue Strecke, also mit etwa 10 Hz.
- **2167 ist der schnellste Messbefehl:** Er liefert Hz, V, Quer- und Längsneigung und Strecke in einer Antwort,
  in 45 ms. Bei laufender Messung ist das ein vollwertiger Ersatz für 2108 mit anschließendem 2003.

## 2. Ablauf einer Messung heute

### Bis 0.12.0 (Einzelmessung), aus dem Protokoll

| Schritt | Zeit |
|---|---|
| Gerät einrichten (nur nach Änderungen) | 0–310 ms |
| 2008 Messung starten | ~ 110 ms |
| 2108 auf das Ergebnis warten | **~ 1800 ms** |
| Zusatzdaten: 2003, 2029, 2021, 2023 | ~ 235 ms |
| Piepton 11003 | ~ 50 ms |
| **Summe** | **1,4–2,5 s** (gemessen ab Messbeginn) |

### Ab 0.12.1 (Dauermessung), aus den Einzelzeiten geschätzt

| Schritt | Zeit |
|---|---|
| Auftrag wartet, bis die laufende Abfrage fertig ist | 0–300 ms |
| 2108 aktuellen Wert holen | ~ 120 ms |
| Zusatzdaten: 2003, 2029, 2021, 2023 | ~ 235 ms |
| Piepton 11003, **vor** der Rückmeldung an die Oberfläche | ~ 50 ms |
| Anzeige in der Oberfläche (Bildtakt 100 ms) | 0–100 ms |
| **Summe** | **~ 0,4–0,7 s** |

**Ausnahme:** Läuft die Dauermessung beim Antippen nicht, kommen 1–1,5 s Anlauf dazu. Das ist der Fall nach 5 min
Untätigkeit (Vorgabe), nach „Stopp“, nach dem ATR/LOCK-Test, nach einem Wechsel des Messmodus und nach dem
Neuverbinden.

## 3. Warum es sich trotzdem langsam anfühlen kann

Diese Vermutungen sind ohne das Rohprotokoll vom Tablet **nicht geprüft**:

1. **Die Dauermessung lief beim Messen nicht.** Etwa weil zwischen zwei Punkten mehr als 5 min vergangen sind,
   oder nach einem Moduswechsel. Dann dauert die erste Messung wieder 1,5–2 s.
2. **Die Funkstrecke am Tablet ist langsamer** als die hier gemessenen 50 ms je Befehl. Jede Messung braucht heute
   sechs bis sieben Befehle nacheinander.
3. **Der Vergleich mit iCON:** iCON zeigt die Strecke ständig an und übernimmt beim Tippen den angezeigten Wert, ohne
   zu warten. Das Feldbuch fragt erst nach dem Antippen beim Gerät nach.

## 4. Möglichkeiten zur Beschleunigung

Geordnet nach Nutzen und Aufwand. Die Zeitangaben sind Schätzungen aus den Werten in Abschnitt 1.

| Nr | Maßnahme | Ersparnis | Aufwand | Nachteil / Risiko |
|---|---|---|---|---|
| A | **Letzten laufenden Wert sofort übernehmen**, wenn er höchstens 0,3 s alt ist (kein neuer Befehl) | 100–400 ms | klein | Der Wert kann bis 0,3 s vor dem Antippen liegen; bei ruhig gehaltenem Lotstab unerheblich |
| B | **Laufend mit 2167 statt 2108 abfragen.** Neigung und Strecke kommen in einer Antwort, 2003 je Messung entfällt | ~ 85 ms je Messung, schnellere Live-Anzeige | klein | Vorher am Gerät prüfen, ob 2167 bei laufender Messung jedes Mal eine neue Strecke liefert |
| C | **Atmosphäre, EDM-Programm und Prismenkonstante nicht je Messung lesen.** Sie werden einmal je Verbindung gelesen und nach jeder Änderung durch das Feldbuch erneuert | ~ 150 ms | klein | Ändert jemand die Werte am Instrument von Hand, steht im Protokoll der alte Wert. Abhilfe: alle paar Minuten im Hintergrund nachlesen |
| D | **Piepton erst nach der Rückmeldung** an die Oberfläche senden | ~ 50 ms | sehr klein | keiner |
| E | **Dauermessung nicht nach 5 min anhalten** (Rechenparameter „Tracking anhalten nach“ = 0) oder die Zeit verlängern | 1–1,5 s bei der ersten Messung nach einer Pause | keiner, nur Einstellung | Höherer Akkuverbrauch am Instrument durch den laufenden Distanzmesser |
| F | **Abfragetakt von 200 auf 100 ms** (das Gerät liefert etwa 10 Hz) | ~ 50 ms im Mittel (frischerer Wert) | sehr klein | Doppelte Last auf der Funkstrecke; bei schwachem Bluetooth eher nachteilig |
| G | **Laufende Strecke ständig anzeigen**, auch im Neupunktmodus (wie iCON) | gefühlt viel, die Wartezeit wird sichtbar | mittel | keiner |
| H | Ergebnis zuerst anzeigen und den Punkt danach speichern | ~ 0–50 ms | mittel | Lohnt nur, wenn das Speichern merklich dauert (z. B. Netzlaufwerk); bisher nicht beobachtet |

**Nicht lohnend:**

- **Höhere Baudrate:** Die Funkstrecke ist nicht durch 9600 Baud begrenzt (Abschnitt 1).
- **Anderes EDM-Programm:** Das Tracking-Programm 7 ist bereits das schnellste.
- **Mehrfachmessung abschalten:** Steht in der Vorgabe ohnehin auf 1 Messung je Punkt.

**Zusammen erreichbar:** Mit A, C und D (und B, falls die Prüfung gelingt) sind es **etwa 0,1–0,2 s** vom
Antippen bis zum gespeicherten Punkt, solange die Dauermessung läuft. Mit E läuft sie praktisch immer.

### Genauigkeit

Die laufende Messung (Tracking) ist ungenauer als die Einzelmessung. Die genauen Werte für das iCR70 stehen im
Datenblatt und sind hier nicht nachgeschlagen. Für Grenzpunkte bleibt die Einzelmessung wählbar: Rechenparameter
„Messen aus laufender Streckenmessung“ ausschalten, dann gelten die Zeiten bis 0.12.0. Eine Erweiterung wäre, bei
Grenzpunkt-Codes automatisch einzeln zu messen.

## 5. Vorschlag zum Vorgehen

1. **Messen mit 0.12.2 am Tablet:** zehn Punkte zügig hintereinander, dann einen nach 6 min Pause.
   Danach `Feldbuchdaten\<Projekt>\<Projekt>-GeoCOM.log` vom Tablet bereitstellen.
2. **Kleine Diagnosehilfe:** In das Rohprotokoll zwei Marken schreiben, „Messen angefordert“ und „Messung
   übergeben“. Dann ist je Messung genau abzulesen, wie lange Feldbuch und Gerät brauchen.
3. **Danach umsetzen:** D, A und C (zusammen klein und risikoarm), dann B nach Prüfung am Gerät. E als Hinweis in der
   Anleitung bzw. als andere Vorgabe.
4. **Kontrolle:** wieder zehn Punkte messen und die Zeiten vergleichen.
