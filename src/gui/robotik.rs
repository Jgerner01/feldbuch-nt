// Zweck:    Bedienung der Zielverfolgung (iCR70): Leiste mit LOCK-Zustand, Einrasten, Stopp und virtuellem Joystick,
//           Warnungen, Live-Ist-Punkt, ATR/LOCK-Test und Wiedergabe einer aufgezeichneten Sitzung
// Hardware: Leica iCON iCR70 über gui::geraet
// Autor:    Johann Gerner

use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, Vec2};

use super::geraet::Geraet;
use crate::daten::einstellungen::Einstellungen;
use crate::daten::modelle::{NeupunktErgebnis, NeupunktRohdaten, StationierungsErgebnis, jetzt};
use crate::daten::projekt::Projekt;
use crate::grundlagen::format::f;
use crate::grundlagen::ton;
use crate::rechnen::neupunkt;
use crate::tachymeter::geocom;
use crate::tachymeter::robotik::dienst::{Auftrag, Live, Zustand};
use crate::tachymeter::robotik::rohlog::{self, Satz};
use crate::tachymeter::robotik::{simulation, stillstand};

const KNOPF: Vec2 = Vec2::new(84.0, 40.0);
const FARBE_BEDIENUNG: Color32 = Color32::from_rgb(30, 100, 160);
const FARBE_STOPP: Color32 = Color32::from_rgb(190, 30, 30);
const FARBE_AUS: Color32 = Color32::from_rgb(90, 95, 110);
const FARBE_LOCK: Color32 = Color32::from_rgb(30, 140, 50);
const FARBE_SUCHT: Color32 = Color32::from_rgb(205, 110, 0);
/// Joystick: Durchmesser [px], größte Drehgeschwindigkeit [rad/s], tote Zone.
const JOYSTICK_PX: f32 = 150.0;
const LEISTE_PX: f32 = 120.0;
const JOYSTICK_MAX: f32 = 0.5;
const JOYSTICK_TOT: f32 = 0.08;
/// Ab diesem Ladestand wird gewarnt [%].
const AKKU_WARNUNG: i32 = 20;
/// Klickton der Absteckung: Bereich [m] und Takt (wie bei GNSS).
const KLICK_BEREICH_M: f64 = 5.0;
const KLICK_TAKT_S_PRO_M: f64 = 0.4;
const KLICK_TAKT_S: (f64, f64) = (0.12, 2.0);

fn zustand_farbe(z: Zustand) -> Color32 {
    match z {
        Zustand::Eingerastet | Zustand::Pause => FARBE_LOCK,
        Zustand::Sucht | Zustand::Vorhersage | Zustand::Faehrt | Zustand::Joystick | Zustand::Misst | Zustand::Verbindet => FARBE_SUCHT,
        Zustand::Ruhe | Zustand::Getrennt => FARBE_AUS,
    }
}

/// Bedienleiste der Zielverfolgung; bei anderen Geräten erscheint nichts.
pub fn leiste(ui: &mut egui::Ui, geraet: &mut Geraet) {
    if !geraet.hat_zielverfolgung() {
        return;
    }
    let joystick_id = egui::Id::new("robotik_joystick");
    let mut joystick: bool = ui.ctx().data(|d| d.get_temp(joystick_id)).unwrap_or(false);
    let st = geraet.robotik.clone();
    if simulation::eingeschaltet() {
        ui.label(RichText::new("SIMULATION – es ist kein Instrument angeschlossen, die Messwerte sind erfunden").strong().color(Color32::RED));
    }
    ui.horizontal_wrapped(|ui| {
        let verbunden = geraet.ist_verbunden();
        let z = if geraet.dienst_laeuft() { st.zustand } else { Zustand::Getrennt };
        let text = if st.neu_verbinden { "verbindet neu …" } else { z.text() };
        ui.add(egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(zustand_farbe(z)).min_size(Vec2::new(120.0, KNOPF.y)).sense(Sense::hover()));
        let frei = verbunden && !geraet.beschaeftigt() && !geraet.reflektorlos;
        let mut auftrag = None;
        let mut knopf = |ui: &mut egui::Ui, an: bool, text: &str, farbe: Color32, tip: &str| {
            ui.add_enabled(an, egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(farbe).min_size(KNOPF)).on_hover_text(tip).clicked()
        };
        if knopf(ui, frei && st.hat_lock && !st.verfolgt, "ATR", FARBE_BEDIENUNG, "Prisma im Sichtfeld genau anzielen") {
            auftrag = Some(Auftrag::AtrZielen);
        }
        if st.verfolgt {
            if st.zustand == Zustand::Pause && knopf(ui, frei, "Fortsetzen", FARBE_LOCK, "Laufende Messung wieder starten") {
                auftrag = Some(Auftrag::Fortsetzen);
            }
            if knopf(ui, frei, "LOCK aus", FARBE_AUS, "Zielverfolgung beenden") {
                auftrag = Some(Auftrag::LockAus);
            }
        } else {
            if knopf(ui, frei && st.hat_lock, "LOCK", FARBE_LOCK, "Prisma im Fenster suchen und einrasten") {
                auftrag = Some(Auftrag::Einrasten { rundum: false });
            }
            if knopf(ui, frei && st.hat_lock, "Rundum", FARBE_SUCHT, "Prisma rundum suchen (SpeedSearch) und einrasten. Das Instrument dreht sich!") {
                auftrag = Some(Auftrag::Einrasten { rundum: true });
            }
        }
        if knopf(ui, verbunden, "■ Stopp", FARBE_STOPP, "Suche, Fahrt und Verfolgung anhalten") {
            geraet.robotik_stopp();
        }
        if knopf(ui, verbunden, "Joystick", if joystick { FARBE_LOCK } else { FARBE_AUS }, "Instrument von hier aus drehen (beendet LOCK)") {
            joystick = !joystick;
        }
        if let Some(a) = auftrag
            && let Err(e) = geraet.robotik_auftrag(a)
        {
            geraet.robotik.meldung = e;
        }
        if let Some(a) = st.akku {
            let t = RichText::new(format!("Akku {a} %"));
            ui.label(if a <= AKKU_WARNUNG { t.strong().color(Color32::RED) } else { t });
        }
        ui.label(&geraet.robotik.meldung);
    });
    if st.akku.is_some_and(|a| a <= AKKU_WARNUNG) {
        ui.colored_label(Color32::RED, "⚠ Akku des Instruments fast leer");
    }
    if st.verbunden && st.lock_gesperrt {
        ui.colored_label(FARBE_SUCHT, "⚠ Das Gerät hat einen ATR/LOCK-Befehl mit GRC 27 abgelehnt (Einzelheiten in der Meldung) – GeoCOM-Robotik-Freischaltung prüfen. Messen von Hand und LOCK über die Taste am Instrument sind möglich.");
    }
    if let Some(w) = &st.warnung {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("⚠ {w}")).strong().color(Color32::RED));
            if ui.button("OK").clicked() {
                geraet.robotik_warnung_gelesen();
            }
        });
    }
    if joystick {
        zeichne_joystick(ui, geraet);
    }
    ui.ctx().data_mut(|d| d.insert_temp(joystick_id, joystick));
}

/// Platzbedarf der Leiste [px] (Absteckfenster).
pub fn leiste_hoehe(ctx: &egui::Context, geraet: &Geraet) -> f32 {
    if !geraet.hat_zielverfolgung() {
        return 0.0;
    }
    let joystick: bool = ctx.data(|d| d.get_temp(egui::Id::new("robotik_joystick"))).unwrap_or(false);
    LEISTE_PX + if joystick { JOYSTICK_PX } else { 0.0 }
}

/// Auslenkung (−1…1) → Geschwindigkeit, quadratisch für feines Zielen.
fn tempo(a: f32) -> f64 {
    if a.abs() < JOYSTICK_TOT { 0.0 } else { f64::from(a * a.abs() * JOYSTICK_MAX) }
}

fn zeichne_joystick(ui: &mut egui::Ui, geraet: &mut Geraet) {
    let (rect, antwort) = ui.allocate_exact_size(Vec2::splat(JOYSTICK_PX), Sense::drag());
    let (mitte, radius) = (rect.center(), JOYSTICK_PX / 2.0 - 4.0);
    let mut v = Vec2::ZERO;
    if antwort.is_pointer_button_down_on()
        && geraet.ist_verbunden()
        && !geraet.beschaeftigt()
        && let Some(p) = antwort.interact_pointer_pos()
    {
        v = (p - mitte) / radius;
        if v.length() > 1.0 {
            v = v.normalized();
        }
        // Nach oben ziehen hebt das Fernrohr (Zenitwinkel wird kleiner)
        geraet.robotik_joystick(tempo(v.x), tempo(v.y));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
    }
    let m = ui.painter();
    m.circle(mitte, radius, Color32::from_rgb(225, 230, 238), Stroke::new(2.0, FARBE_AUS));
    m.line_segment([mitte - Vec2::X * radius, mitte + Vec2::X * radius], Stroke::new(1.0, FARBE_AUS));
    m.line_segment([mitte - Vec2::Y * radius, mitte + Vec2::Y * radius], Stroke::new(1.0, FARBE_AUS));
    m.circle_filled(mitte + v * radius, 20.0, FARBE_BEDIENUNG);
}

/// Pfad des Rohprotokolls eines Projekts (Simulation getrennt, damit sie nie als Nachweis gilt).
pub fn rohlog_pfad(e: &Einstellungen) -> Option<PathBuf> {
    let zusatz = if simulation::eingeschaltet() { "-Simulation" } else { "" };
    if e.ist_geladen() {
        return Some(e.get_pfad(&format!("{}-GeoCOM{zusatz}.log", e.projekt_name)));
    }
    // Android ohne Projekt: im per USB vom PC lesbaren App-Speicher (Fehlersuche am Gerät)
    crate::plattform::ANDROID.then(|| crate::plattform::projekt_basis().join(format!("Ohne-Projekt-GeoCOM{zusatz}.log")))
}

/// Koordinaten des verfolgten Prismenstandorts (Bodenpunkt) aus der laufenden Messung.
pub fn ist_punkt(projekt: &Projekt, st: &StationierungsErgebnis, l: &Live, zielhoehe: f64) -> Option<NeupunktErgebnis> {
    let roh = NeupunktRohdaten {
        aufstellung_id: projekt.station.aufstellung_id.clone(),
        punkt_nr: String::new(),
        code: String::new(),
        hz_gon: l.hz,
        v_gon: l.v,
        strecke_m: l.s,
        zielhoehe_m: zielhoehe,
        zeitstempel: jetzt(),
        standpunkt_nr: String::new(),
        exz_laengs_m: 0.0,
        exz_quer_m: 0.0,
    };
    neupunkt::berechnen(&roh, st, &projekt.rechenparameter.params, None, projekt.station.instrumenten_hoehe)
}

/// Klickton nach Abstand zum Ziel; je näher, desto schneller. In der Toleranz schweigt er.
pub fn annaeherungston(letzter: &mut Option<Instant>, abstand_m: f64, in_toleranz: bool) {
    if in_toleranz || abstand_m >= KLICK_BEREICH_M {
        return;
    }
    let takt = (abstand_m * KLICK_TAKT_S_PRO_M).clamp(KLICK_TAKT_S.0, KLICK_TAKT_S.1);
    if letzter.is_none_or(|t| t.elapsed().as_secs_f64() >= takt) {
        *letzter = Some(Instant::now());
        ton::klick();
    }
}

/// Warnung (einmal je Aufstellung), wenn ein Grenzpunkt nicht mit dem Rundprisma gemessen wird.
pub fn grenzpunkt_warnung(projekt: &Projekt, geraet: &mut Geraet, code: &str) -> Option<String> {
    let e = &projekt.einstellungen;
    let id = &projekt.station.aufstellung_id;
    let rundprisma = e.prisma_name.starts_with("GPR1");
    if !geraet.hat_zielverfolgung() || geraet.reflektorlos || rundprisma || !projekt.rechenparameter.params.robotik.ist_grenzpunkt(code) || geraet.grenzpunkt_gewarnt == *id {
        return None;
    }
    geraet.grenzpunkt_gewarnt.clone_from(id);
    Some(format!("Grenzpunkt mit Prisma „{}“ – für Grenzpunkte das Rundprisma verwenden (360°-Prisma: Zentrierfehler im mm-Bereich).", e.prisma_name))
}

/// Gruppe in der Maske „Messgerät – Kommunikation“: Leiste, Gerätedaten, ATR/LOCK-Test, Wiedergabe.
pub fn gruppe(ui: &mut egui::Ui, projekt: &Projekt, geraet: &mut Geraet, wiedergabe: &mut Option<Wiedergabe>, meldung: &mut String) {
    ui.group(|ui| {
        ui.set_width(ui.available_width());
        ui.strong("Zielverfolgung");
        leiste(ui, geraet);
        if !geraet.robotik.geraet.is_empty() {
            ui.label(&geraet.robotik.geraet);
        }
        let e = &projekt.einstellungen;
        ui.label(format!("Prisma: {}, Konstante {} mm – bitte mit der am Instrument gültigen Konstante vergleichen (360°-Prismen!)", e.prisma_name, f(e.prisma_konstante_mm, 1)));
        ui.label(RichText::new("Zum Messen iCON build beenden: Das Instrument soll nur von einem Programm gesteuert werden (Ausnahme: LOCK-Tasten-Test).").small());
        ui.horizontal_wrapped(|ui| {
            let frei = geraet.ist_verbunden() && !geraet.beschaeftigt();
            if ui
                .add_enabled(frei, egui::Button::new("ATR/LOCK-Test").min_size(Vec2::new(150.0, 32.0)))
                .on_hover_text("Prisma in 10–50 m aufstellen und grob anzielen. Der Test probiert alle Befehle; das Instrument dreht sich dabei selbst.")
                .clicked()
                && let Err(t) = geraet.robotik_auftrag(Auftrag::Pruefung)
            {
                *meldung = t;
            }
            for (text, icon_laeuft) in [("LOCK-Taste testen (iCON läuft)", true), ("LOCK-Taste testen (iCON beendet)", false)] {
                if ui
                    .add_enabled(frei, egui::Button::new(text).min_size(Vec2::new(200.0, 32.0)))
                    .on_hover_text("Dreimal 20 s: jeweils die LOCK-Taste am Instrument drücken und das Prisma langsam bewegen. Nach dem Drücken kann das Instrument dem Prisma folgen.")
                    .clicked()
                    && let Err(t) = geraet.robotik_auftrag(Auftrag::TastenTest { icon_laeuft })
                {
                    *meldung = t;
                }
            }
            if ui.button("Sitzung wiedergeben …").clicked()
                && let Some(p) = crate::plattform::Dateidialog::new().add_filter("GeoCOM-Rohprotokoll", &["log"]).set_directory(&e.projekt_verzeichnis).pick_file()
            {
                match rohlog::lies(&p) {
                    Ok(s) if !s.is_empty() => *wiedergabe = Some(Wiedergabe::neu(p, s)),
                    Ok(_) => *meldung = "Die Datei enthält keine aufgezeichneten Befehle.".into(),
                    Err(t) => *meldung = format!("Rohprotokoll nicht lesbar: {t}"),
                }
            }
        });
        if let Some(b) = geraet.robotik_bericht.take() {
            let name = format!("{}-{}.txt", if b.starts_with("LOCK-Tasten") { "LOCK-Tasten-Test" } else { "ATR-LOCK-Test" }, jetzt().format("%Y%m%d-%H%M%S"));
            // Ohne Projekt: unter Android in den per USB vom PC lesbaren App-Speicher (Ordner „Projekte“)
            let pfad = if e.ist_geladen() {
                e.get_pfad(&name)
            } else if crate::plattform::ANDROID {
                crate::plattform::projekt_basis().join(&name)
            } else {
                crate::grundlagen::pfade::benutzer_get(&name)
            };
            *meldung = match std::fs::write(&pfad, b) {
                Ok(()) => format!("Bericht gespeichert: {}", pfad.display()),
                Err(t) => format!("Bericht konnte nicht gespeichert werden: {t}"),
            };
        }
    });
}

/// Wiedergabe eines Rohprotokolls (nur Ansicht, sendet nichts an ein Gerät).
pub struct Wiedergabe {
    pfad: PathBuf,
    saetze: Vec<Satz>,
    /// Laufende Messungen: (Index in `saetze`, örtliche Lage).
    spur: Vec<(usize, [f64; 3])>,
    stelle: usize,
    laeuft: Option<(Instant, f64)>,
    faktor: f64,
}

impl Wiedergabe {
    pub fn neu(pfad: PathBuf, saetze: Vec<Satz>) -> Self {
        let spur = saetze
            .iter()
            .enumerate()
            .filter(|(_, s)| s.richtung == '<' && s.rpc == geocom::RPC_TMC_GET_SIMPLE_MEA)
            .filter_map(|(i, s)| {
                let m = geocom::parse_antwort(&s.zeile, s.rpc)?;
                let d = m.schraegstrecke_m.filter(|d| *d > 0.0 && m.return_code != Some(1285))?;
                Some((i, stillstand::lokal(m.hz_gon?, m.v_gon?, d)))
            })
            .collect();
        Self { pfad, saetze, spur, stelle: 0, laeuft: None, faktor: 1.0 }
    }

    /// Sekunden seit Beginn der Aufzeichnung.
    fn zeit(&self, i: usize) -> f64 {
        (self.saetze[i].zeit - self.saetze[0].zeit).as_seconds_f64()
    }

    fn fortschreiben(&mut self) {
        let Some((start, ab)) = self.laeuft else {
            return;
        };
        let t = ab + start.elapsed().as_secs_f64() * self.faktor;
        while self.stelle + 1 < self.saetze.len() && self.zeit(self.stelle + 1) <= t {
            self.stelle += 1;
        }
        if self.stelle + 1 == self.saetze.len() {
            self.laeuft = None;
        }
    }

    /// Zeichnet das Fenster; `false`, wenn es geschlossen wurde.
    pub fn zeige(&mut self, ctx: &egui::Context) -> bool {
        self.fortschreiben();
        let mut offen = true;
        egui::Window::new("Sitzung wiedergeben").vscroll(true).open(&mut offen).default_size([760.0, 520.0]).show(ctx, |ui| {
            ui.label(format!("{}   ({} Zeilen)", self.pfad.display(), self.saetze.len()));
            ui.horizontal(|ui| {
                if ui.button(if self.laeuft.is_some() { "❚❚ Pause" } else { "▶ Abspielen" }).clicked() {
                    self.laeuft = if self.laeuft.is_some() { None } else { Some((Instant::now(), self.zeit(self.stelle))) };
                }
                for n in [1.0, 5.0, 20.0] {
                    if ui.selectable_label(self.faktor == n, format!("{n}×")).clicked() {
                        self.faktor = n;
                        self.laeuft = self.laeuft.map(|_| (Instant::now(), self.zeit(self.stelle)));
                    }
                }
                let letzte = self.saetze.len() - 1;
                if ui.add(egui::Slider::new(&mut self.stelle, 0..=letzte).show_value(false)).changed() {
                    self.laeuft = self.laeuft.map(|_| (Instant::now(), self.zeit(self.stelle)));
                }
                ui.label(self.saetze[self.stelle].zeit.format("%d.%m.%Y %H:%M:%S%.3f").to_string());
            });
            self.zeichne_spur(ui);
            for i in self.stelle.saturating_sub(9)..=self.stelle {
                let s = &self.saetze[i];
                let farbe = match s.richtung {
                    '>' => Color32::from_rgb(20, 60, 160),
                    '<' => Color32::from_rgb(20, 110, 40),
                    _ => Color32::from_rgb(150, 80, 0),
                };
                let klartext = (s.richtung == '<').then(|| geocom::parse_antwort(&s.zeile, s.rpc)).flatten().map_or_else(String::new, |m| format!("   {}", m.text()));
                ui.label(RichText::new(format!("{} {} {}{klartext}", s.zeit.format("%H:%M:%S%.3f"), s.richtung, s.zeile)).monospace().size(11.0).color(farbe));
            }
            ui.allocate_space(ui.available_size() * Vec2::new(1.0, 0.0));
        });
        if self.laeuft.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        offen
    }

    /// Weg des Prismas im Grundriss (Instrument = Dreieck).
    fn zeichne_spur(&self, ui: &mut egui::Ui) {
        let (antwort, m) = ui.allocate_painter(Vec2::new(ui.available_width(), 260.0), Sense::hover());
        let r = antwort.rect;
        m.rect_filled(r, 4.0, Color32::from_rgb(250, 251, 254));
        let mut max = 1.0f64;
        for (_, p) in &self.spur {
            max = max.max(p[0].abs()).max(p[1].abs());
        }
        let k = f64::from(r.height() / 2.0 - 12.0) / max;
        let bild = |p: &[f64; 3]| r.center() + Vec2::new((p[0] * k) as f32, (-p[1] * k) as f32);
        let bisher: Vec<_> = self.spur.iter().take_while(|s| s.0 <= self.stelle).map(|s| bild(&s.1)).collect();
        m.text(r.center(), Align2::CENTER_CENTER, "▲", FontId::proportional(16.0), Color32::RED);
        m.text(r.left_top() + Vec2::new(6.0, 4.0), Align2::LEFT_TOP, format!("örtlich, halbe Höhe = {} m", f(max, 1)), FontId::proportional(11.0), FARBE_AUS);
        if let Some(p) = bisher.last() {
            m.circle_filled(*p, 5.0, FARBE_LOCK);
        }
        m.add(egui::Shape::line(bisher, Stroke::new(1.5, FARBE_BEDIENUNG)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joystick_hat_tote_zone_und_vorzeichen() {
        assert_eq!(tempo(0.05), 0.0);
        assert!((tempo(1.0) - 0.5).abs() < 1e-6);
        assert!(tempo(-0.5) < 0.0 && tempo(-0.5) > -0.2);
    }

    #[test]
    fn wiedergabe_liest_nur_gueltige_messungen() {
        let satz = |i: u32, r: char, z: &str| Satz { zeit: chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap().and_hms_opt(8, 0, i).unwrap(), richtung: r, zeile: z.into(), rpc: 2108 };
        let mut w = Wiedergabe::neu(PathBuf::new(), vec![satz(0, '>', "%R1Q,2108,1:200,1"), satz(1, '<', "%R1P,0,1:0,1.0,1.5,20.0"), satz(2, '<', "%R1P,0,2:1285,1.0,1.5,0")]);
        assert_eq!(w.spur.len(), 1);
        w.laeuft = Some((Instant::now(), 1.0));
        w.fortschreiben();
        assert_eq!(w.stelle, 1);
    }
}
