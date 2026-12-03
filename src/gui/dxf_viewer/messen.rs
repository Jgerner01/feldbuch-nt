// Zweck:    Messablauf im DXF-Viewer: Messergebnis des Tachymeters verarbeiten (Neupunkt / Stationierung),
//           Messdaten schreiben, Zielrichtung (Live-Hz) anzeigen
// Hardware: Tachymeter über gui::geraet (GeoCOM / GSI Online)
// Autor:    Johann Gerner

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke, Vec2};

use crate::daten::einstellungen::{PRISMA_360, PRISMA_MINI};
use crate::daten::messdaten;
use crate::daten::messprotokoll::{self, Eintrag, Ereignis};
use crate::daten::modelle::{NeupunktRohdaten, StationierungsErgebnis};
use crate::daten::projekt::Projekt;
use crate::grundlagen::format::{f, parse_zahl};
use crate::grundlagen::{protokoll, ton};
use crate::rechnen::neupunkt;
use crate::rechnen::polar::{EXZ_INFO_GRENZE_M, exzentrizitaet_gross, ist_massstab_eins};
use crate::tachymeter::konfiguration::Konfiguration;
use crate::tachymeter::messung::TachymeterMessung;

use super::{Dialog, DxfViewer};
use crate::gui::geraet::Geraet;
use crate::tachymeter::messablauf::MessErgebnis;

/// Nachkommastellen der Exzentrizitätsfelder nach dem Zurücksetzen.
const EXZ_NULL_TEXT: &str = "0.000";
/// Vollkreis in gon.
const VOLLKREIS_GON: f64 = 400.0;
/// Gon → Radiant.
const GON_ZU_RAD: f64 = std::f64::consts::PI / 200.0;
/// Länge der Zielrichtungslinie als Anteil der kleineren Zeichenflächenseite.
const ZIEL_LINIE_ANTEIL: f32 = 0.45;
/// Zeilenabstand der beiden Winkelwerte am Ende der Zielrichtung [px].
const ZIEL_TEXT_ZEILE_PX: f32 = 13.0;
/// Farbe der Zielrichtung.
const ZIEL_FARBE: Color32 = Color32::from_rgb(220, 30, 30);
/// Strichlänge und Lücke der gestrichelten Zielrichtung [px].
const ZIEL_STRICH_PX: f32 = 8.0;
const ZIEL_LUECKE_PX: f32 = 5.0;

/// Leica-Prismen: (Name, Konstante [mm], Beschreibung).
const PRISMEN: [(&str, f64, &str); 5] = [
    ("GPR1 / GPH1P", 0.0, "Standard-Vollprisma"),
    (PRISMA_360.0, PRISMA_360.1, "360°-Rundprisma"),
    (PRISMA_MINI.0, PRISMA_MINI.1, "Miniaturprisma"),
    ("Folie / Kleintarget", 34.4, "Reflexfolie (EDM Tape)"),
    ("Reflektorlos", 0.0, "Messung ohne Prisma (RL)"),
];

/// Abbildung zum Prismentyp (rechts im Auswahlknopf).
fn prisma_bild(name: &str) -> egui::ImageSource<'static> {
    match name {
        "GPR1 / GPH1P" => egui::include_image!("../../../icons/prisma_standard.png"),
        n if n == PRISMA_360.0 => egui::include_image!("../../../icons/prisma_360.png"),
        n if n == PRISMA_MINI.0 => egui::include_image!("../../../icons/prisma_mini.png"),
        "Folie / Kleintarget" => egui::include_image!("../../../icons/prisma_folie.png"),
        _ => egui::include_image!("../../../icons/prisma_reflektorlos.png"),
    }
}
/// Kantenlänge der Abbildung im Auswahlknopf [px].
const PRISMA_BILD_PX: f32 = 40.0;
/// Abstand der Abbildung zum rechten Knopfrand [px].
const PRISMA_BILD_RAND: f32 = 8.0;
/// Zulässiger Bereich der Prismenkonstante [mm].
const PRISMA_GRENZE_MM: f64 = 50.0;
/// Name bei manuell eingegebener Konstante.
const PRISMA_MANUELL: &str = "Manuell";
/// Toleranz beim Vergleich der Konstanten [mm].
const PRISMA_TOLERANZ_MM: f64 = 1e-6;
/// Abstand der Dialogtasten [px].
const PRISMA_KNOPF: Vec2 = Vec2::new(150.0, 52.0);

fn vorzeichen_text(mm: f64) -> String {
    if mm > 0.0 { format!("+{}", f(mm, 1)) } else { f(mm, 1) }
}

fn finde_prisma(mm: f64) -> Option<usize> {
    PRISMEN.iter().position(|p| (p.1 - mm).abs() < PRISMA_TOLERANZ_MM)
}

/// Gespeicherter Prismenname hat Vorrang, weil mehrere Typen die Konstante 0,0 mm haben.
fn finde_prisma_nach_name(name: &str, mm: f64) -> Option<usize> {
    PRISMEN.iter().position(|p| p.0 == name && (p.1 - mm).abs() < PRISMA_TOLERANZ_MM).or_else(|| finde_prisma(mm))
}

impl DxfViewer {
    /// Öffnet die Prismenauswahl mit der aktuellen Konstante.
    pub(super) fn oeffne_prisma_dialog(&mut self, projekt: &Projekt) {
        let aktuell = projekt.einstellungen.prisma_konstante_mm;
        let auswahl = finde_prisma_nach_name(&projekt.einstellungen.prisma_name, aktuell);
        self.dialog = Some(Dialog::Prisma { auswahl, konstante: f(aktuell, 1) });
    }

    pub(super) fn zeichne_prisma_dialog(&mut self, ctx: &egui::Context, projekt: &mut Projekt, mut auswahl: Option<usize>, mut konstante: String) {
        let mut ergebnis: Option<bool> = None;
        egui::Window::new("Prismenkonstante").vscroll(true).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            for (i, (name, mm, beschreibung)) in PRISMEN.iter().enumerate() {
                let aktiv = auswahl == Some(i);
                let text = format!("{name}\n{beschreibung}  ({} mm)", vorzeichen_text(*mm));
                let fill = if aktiv { Color32::from_rgb(40, 100, 175) } else { Color32::from_rgb(52, 64, 90) };
                let rand = if aktiv { Color32::from_rgb(120, 180, 255) } else { Color32::from_rgb(80, 95, 130) };
                let knopf = egui::Button::new(egui::RichText::new(text).color(Color32::WHITE))
                    .fill(fill)
                    .stroke(Stroke::new(1.0, rand))
                    .min_size(Vec2::new(PRISMA_KNOPF.x * 2.0, PRISMA_KNOPF.y));
                let antwort = ui.add(knopf);
                let bild_rect = egui::Rect::from_min_size(
                    egui::pos2(antwort.rect.right() - PRISMA_BILD_RAND - PRISMA_BILD_PX, antwort.rect.center().y - PRISMA_BILD_PX / 2.0),
                    Vec2::splat(PRISMA_BILD_PX),
                );
                egui::Image::new(prisma_bild(name)).paint_at(ui, bild_rect);
                if antwort.clicked() {
                    auswahl = Some(i);
                    konstante = f(*mm, 1);
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Konstante [mm]:");
                if ui.add(egui::TextEdit::singleline(&mut konstante).desired_width(70.0)).changed() {
                    auswahl = parse_zahl(&konstante).and_then(finde_prisma);
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Übernehmen").clicked() {
                    ergebnis = Some(true);
                }
                if ui.button("Abbrechen").clicked() {
                    ergebnis = Some(false);
                }
            });
        });
        match ergebnis {
            Some(true) => {
                let mm = parse_zahl(&konstante).unwrap_or(0.0).clamp(-PRISMA_GRENZE_MM, PRISMA_GRENZE_MM);
                let name = auswahl.map_or(PRISMA_MANUELL, |i| PRISMEN[i].0);
                projekt.einstellungen.prisma_name = name.to_string();
                projekt.einstellungen.prisma_konstante_mm = mm;
                let _ = projekt.einstellungen.speichern();
                self.status = format!("Prisma: {name}  –  {} mm", vorzeichen_text(mm));
            }
            Some(false) => {}
            None => self.dialog = Some(Dialog::Prisma { auswahl, konstante }),
        }
    }

    /// Wird jeden Bildaufbau aufgerufen: Live-Hz anfordern, Status und Messergebnis übernehmen.
    pub(super) fn bediene_geraet(&mut self, projekt: &mut Projekt, geraet: &mut Geraet) {
        // Wurde die Stationierung außerhalb des Viewers geändert (Fenster Freie Stationierung), Anzeigen erneuern
        if self.gesehene_station_version != projekt.station_version {
            self.nach_standpunktwechsel(projekt);
        }
        geraet.live_hz_aktiv = true;
        // V wird nur für die getrennte Messung (hier) und den Messdaten-Dialog (schaltet selbst ein) abgefragt
        geraet.live_v_aktiv = self.getrennt_messung.is_some() || self.absteckung.is_some();
        self.ziel_hz = geraet.live_hz;
        self.prisma_live = geraet.robotik_live().cloned();
        if let Some(text) = geraet.messung_status() {
            self.status = text.to_string();
        }
        let ergebnis = geraet.nimm_messergebnis().and_then(|e| self.messergebnis_fuer_dialog(e));
        match ergebnis {
            Some(MessErgebnis::Messung(m)) if self.neupunkt_modus && self.getrennt_modus => {
                // Getrennte Messung: nur die Strecke merken, Hz/V folgen beim Übernehmen
                if m.schraegstrecke_m.is_some() {
                    self.getrennt_messung = Some(*m);
                    ton::bestaetigung();
                    self.status = "Strecke gemessen – Ziel anpeilen und „Übernehmen“ drücken.".to_string();
                } else {
                    self.status = "Messung unvollständig (Strecke fehlt).".to_string();
                    ton::fehler();
                }
            }
            Some(MessErgebnis::Messung(m)) => self.verarbeite_messung(projekt, geraet, &m, false),
            Some(MessErgebnis::Fehler(text)) => {
                self.status = format!("Messung fehlgeschlagen: {text}");
                ton::fehler();
            }
            None => {}
        }
    }

    /// Reaktion auf den Messen-Button.
    pub(super) fn messen_geklickt(&mut self, projekt: &Projekt, geraet: &mut Geraet) {
        if !projekt.hat_aktive_aufstellung() {
            self.status = "Kein Standpunkt – bitte zuerst „Neuer Stp“ (oben links).".to_string();
            ton::fehler();
            return;
        }
        let zielhoehe = parse_zahl(&self.txt_zielhoehe).unwrap_or(0.0);
        match geraet.starte_messung(zielhoehe) {
            Ok(()) => self.status = "Messung startet …".to_string(),
            Err(fehler) => {
                self.status = fehler;
                ton::fehler();
            }
        }
    }

    /// Reaktion auf „Fast“ (Knopf oder A-Taste): anliegende Messdaten übernehmen, ohne eine Messung auszulösen.
    pub(super) fn speichern_geklickt(&mut self, projekt: &Projekt, geraet: &mut Geraet) {
        if !projekt.hat_aktive_aufstellung() {
            self.status = "Kein Standpunkt – bitte zuerst „Neuer Stp“ (oben links).".to_string();
            ton::fehler();
            return;
        }
        let zielhoehe = parse_zahl(&self.txt_zielhoehe).unwrap_or(0.0);
        match geraet.starte_uebernahme(zielhoehe) {
            Ok(()) => self.status = "Messdaten werden übernommen …".to_string(),
            Err(fehler) => {
                self.status = fehler;
                ton::fehler();
            }
        }
    }

    /// „Übernehmen“ der getrennten Messung: Strecke aus der Messung, Hz und V von den aktuellen Gerätewerten.
    pub(super) fn uebernimm_getrennte_messung(&mut self, projekt: &mut Projekt, geraet: &mut Geraet) {
        let Some(mut m) = self.getrennt_messung.clone() else {
            return;
        };
        let (Some(hz), Some(v)) = (geraet.live_hz, geraet.live_v) else {
            self.status = "Keine aktuellen Hz/V vom Gerät – bitte kurz warten oder Verbindung prüfen.".to_string();
            return;
        };
        m.hz_gon = Some(hz);
        m.v_gon = Some(v);
        self.getrennt_messung = None;
        self.verarbeite_messung(projekt, geraet, &m, true);
    }

    fn lese_exzentrizitaet(text: &str) -> f64 {
        parse_zahl(text).unwrap_or(0.0)
    }

    fn exzentrizitaet_zuruecksetzen(&mut self) {
        self.txt_exz_laengs = EXZ_NULL_TEXT.to_string();
        self.txt_exz_quer = EXZ_NULL_TEXT.to_string();
    }

    /// Lokales System als Station: Standpunkt im Ursprung, keine Drehung, Maßstab 1.
    fn lokale_station() -> StationierungsErgebnis {
        StationierungsErgebnis { massstab: 1.0, konvergiert: true, ist_lokales_system: true, ..StationierungsErgebnis::default() }
    }

    /// Port von VerarbeiteMiessung des Originals. Standpunkt, Instrumentenhöhe und AufstellungId kommen immer aus
    /// der aktiven Aufstellung; ohne aktive Aufstellung wird nichts gespeichert.
    fn verarbeite_messung(&mut self, projekt: &mut Projekt, geraet: &mut Geraet, m: &TachymeterMessung, getrennt: bool) {
        if !projekt.hat_aktive_aufstellung() {
            self.status = "Kein Standpunkt – bitte zuerst „Neuer Stp“ (oben links). Messung nicht gespeichert.".to_string();
            ton::fehler();
            return;
        }
        let (Some(hz), Some(v), Some(strecke)) = (m.hz_gon, m.v_gon, m.schraegstrecke_m) else {
            self.status = "Messung unvollständig (Hz, V oder Strecke fehlt).".to_string();
            ton::fehler();
            return;
        };

        let konfig = Konfiguration::aus_einstellungen(&projekt.einstellungen);
        let warnung = konfig.pruefe_messung(geraet.protokoll(), m);
        if let Some(w) = &warnung {
            protokoll::log("KONFIG", w);
        }

        let mut punkt_nr = self.txt_punkt_nr.trim().to_string();
        let code = self.txt_code.trim().to_string();
        let zielhoehe = m.zielhoehe_m.unwrap_or(0.0);

        if self.neupunkt_modus {
            if punkt_nr.is_empty() {
                punkt_nr = self.neupunkt_zaehler.to_string();
            }
            let grenzpunkt = crate::gui::robotik::grenzpunkt_warnung(projekt, geraet, &code);
            self.verarbeite_neupunkt(projekt, m, punkt_nr, code, (hz, v, strecke, zielhoehe), getrennt);
            if let Some(w) = grenzpunkt {
                self.dialog = Some(Dialog::Hinweis { titel: "Grenzpunkt".into(), text: w });
            }
        } else {
            // Anschlusspunkte werden über den identischen Punkt im Plan gemessen (Dialog „Messdaten eingeben“)
            messprotokoll::protokolliere(
                &projekt.einstellungen,
                Eintrag::neu(Ereignis::Verworfen)
                    .mit_messung(m)
                    .mit_prisma(&projekt.einstellungen)
                    .mit_aufstellung(&projekt.station)
                    .punkt(&punkt_nr, "", &code)
                    .text("Messung im Stationierungsmodus ohne Punktbezug"),
            );
            self.status = "Stationierungsmodus: bitte den identischen Punkt im Plan antippen und dort messen (nur im Messprotokoll als verworfen vermerkt).".to_string();
            ton::fehler();
        }

        if let Some(w) = warnung {
            self.status.push_str(&format!("  ⚠ {w}"));
        }
    }

    fn verarbeite_neupunkt(&mut self, projekt: &mut Projekt, m: &TachymeterMessung, punkt_nr: String, code: String, (hz, v, strecke, zielhoehe): (f64, f64, f64, f64), getrennt: bool) {
        let standpunkt = projekt.station.standpunkt_nr.clone();
        let instr_hoehe = projekt.station.instrumenten_hoehe;
        let roh = NeupunktRohdaten {
            aufstellung_id: projekt.station.aufstellung_id.clone(),
            punkt_nr: punkt_nr.clone(),
            code,
            hz_gon: hz,
            v_gon: v,
            strecke_m: strecke,
            zielhoehe_m: zielhoehe,
            zeitstempel: m.zeitstempel,
            standpunkt_nr: standpunkt.clone(),
            exz_laengs_m: Self::lese_exzentrizitaet(&self.txt_exz_laengs),
            exz_quer_m: Self::lese_exzentrizitaet(&self.txt_exz_quer),
        };
        // Messprotokoll zuerst (lückenlos, auch wenn die Messdatei nicht geschrieben werden kann)
        let vorschlag = self.neupunkt_zaehler.to_string();
        let mut eintrag = Eintrag::neu(Ereignis::Messung)
            .mit_messung(m)
            .mit_prisma(&projekt.einstellungen)
            .mit_aufstellung(&projekt.station)
            .punkt(&punkt_nr, messdaten::TYP_NEUPUNKT, &roh.code)
            .werte(hz, v, strecke, zielhoehe)
            .exzentrizitaet(roh.exz_laengs_m, roh.exz_quer_m);
        if getrennt {
            eintrag = eintrag.quelle(messprotokoll::QUELLE_GETRENNT).text("Strecke gemessen, Hz/V danach vom Gerät übernommen");
        }
        if punkt_nr != vorschlag {
            eintrag = eintrag.text(format!("Punktnummer von Hand (Vorschlag {vorschlag})"));
        }
        let vorher = messprotokoll::finde_messung(&projekt.einstellungen, &roh.aufstellung_id, &punkt_nr, messdaten::TYP_NEUPUNKT);
        if let (Some(lfd), Some(alt)) = (messprotokoll::protokolliere(&projekt.einstellungen, eintrag), vorher) {
            messprotokoll::protokolliere(
                &projekt.einstellungen,
                Eintrag::neu(Ereignis::Ersetzt)
                    .mit_aufstellung(&projekt.station)
                    .punkt(&punkt_nr, messdaten::TYP_NEUPUNKT, "")
                    .bezug(Some(alt))
                    .quelle(messprotokoll::QUELLE_PROGRAMM)
                    .text(format!("gleiche Nummer erneut gemessen, ersetzt durch LfdNr {lfd}")),
            );
        }
        if let Err(e) = messdaten::schreibe_neupunktmessung(&projekt.einstellungen, &roh, &standpunkt, instr_hoehe) {
            self.status = format!("Messdaten konnten nicht gespeichert werden: {e}");
            ton::fehler();
            return;
        }
        ton::bestaetigung();

        let mut info = format!("NP {punkt_nr}: Hz={}  V={}  D={} m", f(hz, 4), f(v, 4), f(strecke, 3));

        let station = if self.lokales_system {
            self.ziel_hz = Some(hz);
            Some(Self::lokale_station())
        } else if projekt.hat_gueltige_station() {
            projekt.station.ergebnis.clone()
        } else {
            None
        };

        let ergebnis = station.and_then(|station| {
            let params = projekt.rechenparameter.params.clone();
            neupunkt::berechnen(&roh, &station, &params, None, instr_hoehe)
        });
        match ergebnis {
            Some(erg) => {
                if let Err(fehler) = projekt.neupunkte.hinzufuegen_oder_ersetzen(roh.clone(), erg.clone()) {
                    self.status = format!("Neupunkt konnte nicht gespeichert werden: {fehler}");
                    return;
                }
                self.baue_neupunkte_overlay(projekt);
                if self.lokales_system && self.ausserhalb_sichtbar(erg.r, erg.h) {
                    self.lokal_zeigen_ausstehend = true;
                }
                info = format!("NP {punkt_nr} ({standpunkt}):  R={}  H={}", f(erg.r, 3), f(erg.h, 3));
                if erg.ist_3d {
                    info.push_str(&format!("  Höhe={}", f(erg.hoehe, 3)));
                }
                if !ist_massstab_eins(erg.verwendeter_massstab) {
                    info.push_str(&format!("  (m = {})", f(erg.verwendeter_massstab, 6)));
                }
            }
            None => {
                // Rohdaten bleiben der Aufstellung zugeordnet; die Koordinaten entstehen bei der Übernahme der Stationierung
                if let Err(fehler) = projekt.neupunkte.rohdaten_hinzufuegen(roh.clone()) {
                    self.status = format!("Neupunkt konnte nicht gespeichert werden: {fehler}");
                    return;
                }
                info = format!("NP {punkt_nr} gespeichert ({standpunkt}, Stationierung offen – Koordinaten folgen bei der Übernahme)");
            }
        }

        if exzentrizitaet_gross(roh.exz_laengs_m, roh.exz_quer_m) {
            info.push_str(&format!("  ⚠ Exzentrizität eL={} eQ={} m (> {} m)", f(roh.exz_laengs_m, 3), f(roh.exz_quer_m, 3), f(EXZ_INFO_GRENZE_M, 0)));
        }
        self.exzentrizitaet_zuruecksetzen();
        self.status = info;

        // Zähler erhöhen, wenn die Punktnummer numerisch ist
        if let Ok(nummer) = punkt_nr.parse::<i32>() {
            self.neupunkt_zaehler = nummer.saturating_add(1);
            projekt.einstellungen.neupunkt_zaehler = self.neupunkt_zaehler;
            let _ = projekt.einstellungen.speichern();
            self.txt_punkt_nr = self.neupunkt_zaehler.to_string();
        }
    }

    /// Liegt der Weltpunkt außerhalb der Zeichenfläche?
    fn ausserhalb_sichtbar(&self, r: f64, h: f64) -> bool {
        let halb_x = f64::from(self.canvas_groesse.x) / 2.0 / self.scale;
        let halb_y = f64::from(self.canvas_groesse.y) / 2.0 / self.scale;
        (r - self.mitte[0]).abs() > halb_x || (h - self.mitte[1]).abs() > halb_y
    }

    /// Standpunkt und Orientierung für die Zielrichtung: (R, H, Orientierung [gon]).
    fn ziel_standpunkt(&self, projekt: &Projekt) -> Option<(f64, f64, f64)> {
        if self.lokales_system {
            return Some((0.0, 0.0, 0.0));
        }
        projekt.station.ergebnis.as_ref().filter(|_| projekt.hat_gueltige_station()).map(|e| (e.r, e.h, e.orientierung_gon))
    }

    /// Laufende Position des verfolgten Prismas im Plan.
    pub(super) fn zeichne_prisma_live(&self, maler: &egui::Painter, ansicht: &crate::dxf::entity::Ansicht, projekt: &Projekt) {
        let Some(l) = &self.prisma_live else {
            return;
        };
        let station = if self.lokales_system { Some(Self::lokale_station()) } else { projekt.station.ergebnis.clone().filter(|_| projekt.hat_gueltige_station()) };
        let zh = parse_zahl(&self.txt_zielhoehe).unwrap_or(0.0);
        if let Some(p) = station.and_then(|st| crate::gui::robotik::ist_punkt(projekt, &st, l, zh)) {
            let q = ansicht.zu_bildschirm(p.r, p.h);
            let farbe = Color32::from_rgb(0, 140, 60);
            maler.circle_filled(q, 4.0, farbe);
            maler.circle_stroke(q, 11.0, Stroke::new(2.5, farbe));
            maler.text(q + Vec2::new(14.0, 0.0), Align2::LEFT_CENTER, "Prisma", FontId::proportional(13.0), farbe);
        }
    }

    /// Zeichnet die Zielrichtung als rot gestrichelte Linie vom Standpunkt aus.
    pub(super) fn zeichne_zielrichtung(&self, maler: &egui::Painter, ansicht: &crate::dxf::entity::Ansicht, projekt: &Projekt) {
        let (Some(hz), Some((r, h, ori))) = (self.ziel_hz, self.ziel_standpunkt(projekt)) else {
            return;
        };
        let richtung = (hz + ori).rem_euclid(VOLLKREIS_GON);
        let winkel = richtung * GON_ZU_RAD;
        let start = ansicht.zu_bildschirm(r, h);
        // Textposition wie bisher; die Linie läuft darüber hinaus bis sicher über den Bildschirmrand
        let text_abstand = self.canvas_groesse.x.min(self.canvas_groesse.y) * ZIEL_LINIE_ANTEIL;
        let mitte_zeichenflaeche = Pos2::new(self.canvas_groesse.x / 2.0, self.canvas_groesse.y / 2.0);
        let laenge = self.canvas_groesse.length() * 2.0 + (start - mitte_zeichenflaeche).length();
        let einheit = Vec2::new(winkel.sin() as f32, -(winkel.cos() as f32));
        let stift = Stroke::new(1.5, ZIEL_FARBE);
        let mut pos = 0.0;
        while pos < laenge {
            let ende = (pos + ZIEL_STRICH_PX).min(laenge);
            maler.line_segment([start + einheit * pos, start + einheit * ende], stift);
            pos += ZIEL_STRICH_PX + ZIEL_LUECKE_PX;
        }
        // Hz und t untereinander
        let text_pos: Pos2 = start + einheit * text_abstand;
        let schrift = FontId::monospace(11.0);
        maler.text(text_pos, Align2::CENTER_BOTTOM, format!("t  {}", f(richtung, 4)), schrift.clone(), ZIEL_FARBE);
        let obere_zeile = text_pos - Vec2::new(0.0, ZIEL_TEXT_ZEILE_PX);
        maler.text(obere_zeile, Align2::CENTER_BOTTOM, format!("Hz {}", f(hz, 4)), schrift, ZIEL_FARBE);
    }
}
