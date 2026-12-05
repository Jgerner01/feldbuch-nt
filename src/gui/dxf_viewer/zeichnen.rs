// Zweck:    Oberfläche des DXF-Viewers: Statusleiste, Seitenleiste, Zeichenfläche, Aktionen und Dialoge
// Hardware: keine
// Autor:    Johann Gerner

use super::*;
use crate::daten::punktlisten::NeupunktSchluessel;

/// Zeichnet eine Entity; Polylinien werden während der Bewegung ausgedünnt (Punkte unter `DUENN_PX` Abstand entfallen).
fn zeichne_entity(e: &DxfEntity, maler: &egui::Painter, a: &Ansicht, farbe: Color32, breite: f32, bewegung: bool) {
    if let (true, Art::LwPolyline { punkte, geschlossen }) = (bewegung, &e.art) {
        let mut pts: Vec<Pos2> = Vec::with_capacity(punkte.len().min(256));
        for p in punkte {
            let q = a.zu_bildschirm(p.0, p.1);
            if pts.last().is_none_or(|l| (q.x - l.x).abs() + (q.y - l.y).abs() >= DUENN_PX) {
                pts.push(q);
            }
        }
        // Der letzte Punkt bleibt immer erhalten
        if let Some(l) = punkte.last() {
            let q = a.zu_bildschirm(l.0, l.1);
            if pts.last() != Some(&q) {
                pts.push(q);
            }
        }
        if *geschlossen && pts.len() > 1 {
            pts.push(pts[0]);
        }
        if pts.len() >= 2 {
            maler.add(egui::Shape::line(pts, Stroke::new(breite, farbe)));
        }
        return;
    }
    e.zeichne_bildschirm(maler, a, farbe, breite);
}

/// Eingabefelder der Toolbar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FeldArt {
    Code,
    PunktNr,
    Zielhoehe,
    ExzLaengs,
    ExzQuer,
}

/// Senkrechte Trennlinie der Toolbar.
pub fn trenner(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, TRENNER_FARBE);
}

/// Signallampe: Farbe nach Stationierungsqualität, schwarz ohne Stationierung.
pub fn zeichne_lampe(maler: &egui::Painter, rect: Rect, farbe: Option<Color32>) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0 - 2.0;
    match farbe {
        None => {
            maler.circle_filled(c, r, Color32::BLACK);
        }
        Some(f) => {
            maler.circle_filled(c, r, f);
            maler.circle_filled(c, r * 0.55, Color32::from_rgba_unmultiplied(255, 255, 255, 90));
            let g = r * 0.35;
            maler.circle_filled(Pos2::new(c.x - r * 0.5, c.y - r * 0.55), g, Color32::from_rgba_unmultiplied(255, 255, 255, 120));
        }
    }
    maler.circle_stroke(c, r, Stroke::new(1.5, Color32::from_rgb(80, 80, 80)));
}

/// Farben eines Seitenleistenknopfes.
#[derive(Clone, Copy)]
struct KnopfFarben {
    fill: Color32,
    fore: Color32,
    rand: Color32,
    /// Zustand eines Umschalters: `Some(true)` eingeschaltet (orange Rahmen), `Some(false)` ausgeschaltet (abgedunkelt).
    an: Option<bool>,
}

/// Farben mit Umschalterzustand (für Knöpfe mit Grafik).
const fn zust(f: KnopfFarben, an: bool) -> KnopfFarben {
    KnopfFarben { an: Some(an), ..f }
}

const fn farben(fill: (u8, u8, u8), fore: (u8, u8, u8), rand: (u8, u8, u8)) -> KnopfFarben {
    KnopfFarben { fill: Color32::from_rgb(fill.0, fill.1, fill.2), fore: Color32::from_rgb(fore.0, fore.1, fore.2), rand: Color32::from_rgb(rand.0, rand.1, rand.2), an: None }
}

const BASIS: (u8, u8, u8) = (68, 74, 92);
const BASIS_RAND: (u8, u8, u8) = (85, 92, 115);
const AKTIV_FARBEN: KnopfFarben = farben((200, 120, 30), (255, 255, 255), (220, 140, 50));
const INAKTIV_FARBEN: KnopfFarben = farben((190, 190, 190), (30, 30, 30), (160, 160, 160));
const BLAU_FARBEN: KnopfFarben = farben((52, 110, 190), (255, 255, 255), (40, 90, 165));
const ROT_FARBEN: KnopfFarben = farben((150, 38, 38), (255, 255, 255), (120, 28, 28));

/// Inhalt eines Seitenleistenknopfes.
enum Inhalt {
    Bild(egui::ImageSource<'static>),
    /// Bild, das den Knopf bis auf einen schmalen Rand ausfüllt.
    BildVoll(egui::ImageSource<'static>),
    Text(&'static str, f32),
}

/// Abstand des vollflächigen Bildes zum Knopfrand [pt].
const BILD_VOLL_RAND: f32 = 2.0;

/// Grafik eines Knopfes (fertige Kachel, 96 × 96 px).
pub(super) fn knopfbild(name: &str) -> egui::ImageSource<'static> {
    use egui::include_image;
    match name {
        "open" => include_image!("../../../icons/btn_dxf_oeffnen.png"),
        "import_kor" => include_image!("../../../icons/btn_import_kor.png"),
        "import_json" => include_image!("../../../icons/btn_import_json.png"),
        "zoom_in" => include_image!("../../../icons/btn_zoom_plus.png"),
        "zoom_out" => include_image!("../../../icons/btn_zoom_minus.png"),
        "fit" => include_image!("../../../icons/btn_einpassen.png"),
        "snap" => include_image!("../../../icons/btn_punktfang.png"),
        "fang_punkt" => include_image!("../../../icons/btn_fang_punkt.png"),
        "fang_linie" => include_image!("../../../icons/btn_fang_linie.png"),
        "points" => include_image!("../../../icons/btn_katasterpunkte.png"),
        "dxf_toggle" => include_image!("../../../icons/btn_dxf_anzeige.png"),
        "new" => include_image!("../../../icons/btn_dxf_leeren.png"),
        "loeschen" => include_image!("../../../icons/btn_loeschen.png"),
        "index" => include_image!("../../../icons/btn_index.png"),
        "digital" => include_image!("../../../icons/btn_digital.png"),
        "aufnahme" => include_image!("../../../icons/btn_aufnahmetest.png"),
        "freie_stationierung" => include_image!("../../../icons/freie_stationierung.png"),
        "polarpunkte" => include_image!("../../../icons/btn_polarpunkte.png"),
        "festpunkte" => include_image!("../../../icons/btn_festpunkte.png"),
        "flaeche" => include_image!("../../../icons/btn_flaeche.png"),
        "prisma" => include_image!("../../../icons/btn_prisma.png"),
        "edm_prisma" => include_image!("../../../icons/btn_edm_prisma.png"),
        "edm_rl" => include_image!("../../../icons/btn_edm_rl.png"),
        "laser" => include_image!("../../../icons/btn_laser.png"),
        "pdf" => include_image!("../../../icons/btn_pdf.png"),
        "dxf_export" => include_image!("../../../icons/btn_dxf_export.png"),
        "neuer_stp" => include_image!("../../../icons/btn_neuer_stp.png"),
        "kontrolle" => include_image!("../../../icons/btn_kontrolle.png"),
        _ => include_image!("../../../icons/btn_abstecken.png"),
    }
}

fn bild(name: &str) -> Inhalt {
    Inhalt::BildVoll(knopfbild(name))
}

/// Knopf, der nur aus seiner Grafik besteht. `an`: Zustand eines Umschalters (orange Rahmen bzw. abgedunkelt);
/// unter der Maus erscheint ein heller Rahmen, gesperrte Knöpfe sind abgedunkelt.
pub(super) fn bildknopf(ui: &mut egui::Ui, quelle: egui::ImageSource<'static>, groesse: Vec2, an: Option<bool>) -> egui::Response {
    let antwort = ui.add_sized(groesse, egui::Button::new("").frame(false));
    let seite = groesse.x.min(groesse.y) - 2.0 * BILD_VOLL_RAND;
    let flaeche = Rect::from_center_size(antwort.rect.center(), Vec2::splat(seite));
    let gedimmt = an == Some(false) || !ui.is_enabled();
    let tint = if gedimmt { Color32::from_rgba_unmultiplied(255, 255, 255, 100) } else { Color32::WHITE };
    egui::Image::new(quelle).tint(tint).paint_at(ui, flaeche);
    let rahmen = antwort.rect.shrink(0.5);
    if an == Some(true) {
        ui.painter().rect_stroke(rahmen, 9.0, Stroke::new(2.5, Color32::from_rgb(255, 170, 40)), egui::StrokeKind::Inside);
    } else if antwort.hovered() && ui.is_enabled() {
        ui.painter().rect_stroke(rahmen, 9.0, Stroke::new(2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 190)), egui::StrokeKind::Inside);
    }
    antwort
}

fn seitenknopf(ui: &mut egui::Ui, inhalt: Inhalt, f: KnopfFarben, tooltip: &str) -> bool {
    seitenknopf_antwort(ui, inhalt, f, tooltip).clicked()
}

/// Menü am Hauptknopf `haupt`, bedienbar mit Finger und Maus: ein Klick (Antippen) auf den Hauptknopf öffnet es,
/// ein Klick auf einen Eintrag löst dessen Aktion aus und schließt es. Ein Klick daneben, ein erneuter Klick auf
/// den Hauptknopf oder Esc schließen es ohne Aktion. Es ist immer nur ein Menü offen.
/// (Früher klappte das Menü beim Überfahren auf; auf dem Touchscreen des Toughpad gibt es kein Überfahren, das
/// Menü klappte deshalb sofort wieder zu.) `nach_links`: Menü links neben dem Knopf (Seitenleiste), sonst darunter.
pub(super) fn ausklappmenue(ctx: &egui::Context, id: &str, haupt: &egui::Response, nach_links: bool, inhalt: impl FnOnce(&mut egui::Ui)) {
    let menue_id = egui::Id::unique(("ausklappmenue", id));
    // Id des gerade offenen Menüs (gemeinsam für alle Menüs, damit sich beim Öffnen die anderen schließen)
    let offen_id = egui::Id::unique("ausklappmenue_offen");
    let war_offen = ctx.data(|d| d.get_temp::<egui::Id>(offen_id)) == Some(menue_id);
    let mut offen = if haupt.clicked() { !war_offen } else { war_offen };
    if offen && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        offen = false;
    }
    if offen {
        // offenes Menü am Hauptknopf kennzeichnen
        haupt.ctx.layer_painter(haupt.layer_id).rect_stroke(haupt.rect.expand(1.0), 9.0, Stroke::new(2.5, Color32::from_rgb(255, 170, 40)), egui::StrokeKind::Outside);
        let (pos, pivot) = if nach_links {
            (Pos2::new(haupt.rect.left() - 2.0, haupt.rect.top()), Align2::RIGHT_TOP)
        } else {
            (Pos2::new(haupt.rect.left(), haupt.rect.bottom() + 2.0), Align2::LEFT_TOP)
        };
        egui::Area::new(menue_id).order(egui::Order::Foreground).pivot(pivot).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                ui.horizontal(inhalt);
            });
        });
        // Klick auf einen Eintrag (Aktion ist ausgelöst) oder daneben: Menü schließen
        if !haupt.clicked() && ctx.input(|i| i.pointer.any_click()) {
            offen = false;
        }
    }
    ctx.data_mut(|d| {
        if offen {
            d.insert_temp(offen_id, menue_id);
        } else if war_offen || d.get_temp::<egui::Id>(offen_id) == Some(menue_id) {
            d.remove::<egui::Id>(offen_id);
        }
    });
}

/// Eintrag einer Ausklappgruppe der Seitenleiste.
struct Eintrag<'a> {
    symbol: &'static str,
    farben: KnopfFarben,
    tip: &'a str,
    aktiv: bool,
}

fn eintrag<'a>(symbol: &'static str, farben: KnopfFarben, tip: &'a str, aktiv: bool) -> Eintrag<'a> {
    Eintrag { symbol, farben, tip, aktiv }
}

/// Grafik eines Eintrags (Name siehe `knopfbild`).
fn symbol_inhalt(symbol: &'static str) -> Inhalt {
    bild(symbol)
}

/// Ausklappgruppe der Seitenleiste: ein Knopf; ein Klick (Antippen) zeigt die Einträge links daneben.
/// Liefert den Index des angeklickten Eintrags.
fn gruppenknopf(ui: &mut egui::Ui, id: &str, haupt: &'static str, f: KnopfFarben, aktiv: bool, eintraege: &[Eintrag]) -> Option<usize> {
    let antwort = ui.add_enabled_ui(aktiv, |ui| seitenknopf_antwort(ui, symbol_inhalt(haupt), f, "")).inner;
    if !aktiv {
        return None;
    }
    let mut gewaehlt = None;
    ausklappmenue(&ui.ctx().clone(), id, &antwort, true, |ui| {
        for (i, e) in eintraege.iter().enumerate() {
            let klick = ui.add_enabled_ui(e.aktiv, |ui| seitenknopf(ui, symbol_inhalt(e.symbol), e.farben, e.tip)).inner;
            if klick {
                gewaehlt = Some(i);
            }
        }
    });
    gewaehlt
}

fn seitenknopf_antwort(ui: &mut egui::Ui, inhalt: Inhalt, f: KnopfFarben, tooltip: &str) -> egui::Response {
    let groesse = Vec2::splat(KNOPF_GROESSE);
    let mit_tip = |a: egui::Response| if tooltip.is_empty() { a } else { a.on_hover_text(tooltip) };
    if let Inhalt::BildVoll(quelle) = inhalt {
        return mit_tip(bildknopf(ui, quelle, groesse, f.an));
    }
    let knopf = match inhalt {
        Inhalt::BildVoll(_) => unreachable!(),
        Inhalt::Bild(quelle) => egui::Button::image(egui::Image::new(quelle).fit_to_exact_size(Vec2::splat(26.0))),
        Inhalt::Text(text, groesse_pt) => egui::Button::new(egui::RichText::new(text).strong().size(groesse_pt).color(f.fore)),
    }
    .fill(f.fill)
    .stroke(Stroke::new(1.0, f.rand))
    .min_size(groesse);
    mit_tip(ui.add_sized(groesse, knopf))
}

/// Dunkles Fadenkreuz mit weißem Saum, auf hellem und dunklem Grund gut zu erkennen.
fn zeichne_flaechen_zeiger(maler: &egui::Painter, pos: Pos2) {
    const ARM: f32 = 14.0;
    const LUECKE: f32 = 3.0;
    for (breite, farbe) in [(4.5, Color32::WHITE), (1.8, Color32::from_rgb(200, 0, 40))] {
        let stift = Stroke::new(breite, farbe);
        maler.line_segment([Pos2::new(pos.x - ARM, pos.y), Pos2::new(pos.x - LUECKE, pos.y)], stift);
        maler.line_segment([Pos2::new(pos.x + LUECKE, pos.y), Pos2::new(pos.x + ARM, pos.y)], stift);
        maler.line_segment([Pos2::new(pos.x, pos.y - ARM), Pos2::new(pos.x, pos.y - LUECKE)], stift);
        maler.line_segment([Pos2::new(pos.x, pos.y + LUECKE), Pos2::new(pos.x, pos.y + ARM)], stift);
    }
    maler.circle_filled(pos, 2.0, Color32::from_rgb(200, 0, 40));
}

/// Koordinaten als Statustext.
fn koordinaten_text(x: f64, y: f64) -> String {
    format!("R: {}   H: {}", de(x, 3), de(y, 3))
}

impl DxfViewer {
    // ── Statusleiste ──────────────────────────────────────────────────────────

    pub(super) fn zeichne_statusleiste(&mut self, ui: &mut egui::Ui, projekt: &mut Projekt) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(STATUS_LABEL_BREITE - 6.0, 20.0), Sense::hover());
            ui.painter().with_clip_rect(rect).text(Pos2::new(rect.left(), rect.center().y), Align2::LEFT_CENTER, &self.status, FontId::monospace(12.0), STATUS_TEXT);

            let text = |s: &str| egui::RichText::new(s.to_string()).size(12.0).color(Color32::from_rgb(30, 30, 30));
            if self.punkt_index.is_some() {
                ui.checkbox(&mut self.marker_sichtbar, text("DXF-Punkte")).on_hover_text("DXF-Punktnummern ein-/ausblenden");
            }
            if ui.checkbox(&mut self.neupunkte_sichtbar, text("Neupunkte")).on_hover_text("Gemessene Neupunkte ein-/ausblenden").changed() {
                projekt.einstellungen.neupunkte_visible = self.neupunkte_sichtbar;
                let _ = projekt.einstellungen.speichern();
            }
            if ui
                .checkbox(&mut self.residuen_sichtbar, text("Residuen"))
                .on_hover_text("Residuen, Residuenellipsen und Konfidenzellipse des Standpunkts ein-/ausblenden\nWenn aktiv: Mausrad skaliert die Ellipsen")
                .changed()
            {
                projekt.einstellungen.residual_visible = self.residuen_sichtbar;
                let _ = projekt.einstellungen.speichern();
                if self.residuen_sichtbar && !self.ellipsen.is_empty() {
                    self.auto_skaliere_ellipsen();
                }
            }
            ui.checkbox(&mut self.zielstrahlen_sichtbar, text("Zielstrahlen"))
                .on_hover_text("Linien vom Standpunkt zu den Anschlusspunkten, farbig nach Querabweichung");
            for layer in &mut self.import_layer {
                ui.checkbox(&mut layer.sichtbar, text(&layer.name)).on_hover_text(layer.name.clone());
            }
            // Platzbedarf für das seitliche Blättern auf schmalen Bildschirmen
            self.leisten_bedarf[2] = ui.min_rect().width() + if self.lokales_system { 140.0 } else { 8.0 };

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.lokales_system {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Lokales System").strong().size(12.0).color(Color32::from_rgb(160, 40, 20)));
                }
            });
        });
    }

    // ── Seitenleiste ──────────────────────────────────────────────────────────

    pub(super) fn zeichne_seitenleiste(&mut self, ui: &mut egui::Ui, projekt: &mut Projekt) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let basis = farben(BASIS, (210, 215, 230), BASIS_RAND);
        // Im Auswahlmodus nur grafische Funktionen (Zoom, Einpassen, Snap, Sichtbarkeit); Rest ausgegraut
        let frei = !self.ist_auswahl();
        let knopf = |ui: &mut egui::Ui, inhalt: Inhalt, f: KnopfFarben, tooltip: &str| ui.add_enabled_ui(frei, |ui| seitenknopf(ui, inhalt, f, tooltip)).inner;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                // Dateien: DXF öffnen, KOR/CSV importieren, JSON importieren
                let datei = gruppenknopf(
                    ui,
                    "datei",
                    "open",
                    BLAU_FARBEN,
                    frei,
                    &[eintrag("open", BLAU_FARBEN, "DXF-Datei öffnen", true), eintrag("import_kor", ROT_FARBEN, "KOR / CSV importieren", true), eintrag("import_json", ROT_FARBEN, "JSON importieren", true)],
                );
                match datei {
                    Some(0) => self.datei_oeffnen(projekt),
                    Some(1) => self.import_kor_csv(projekt),
                    Some(2) => self.import_json(projekt),
                    _ => {}
                }
                ui.add_space(6.0);
                // Zoom: Zoom +, Zoom −, Einpassen
                let zoom = gruppenknopf(ui, "zoom", "zoom_in", basis, true, &[eintrag("zoom_in", basis, "Zoom +", true), eintrag("zoom_out", basis, "Zoom −", true), eintrag("fit", basis, "Einpassen", true)]);
                match zoom {
                    Some(0) => self.zoom(ZOOM_KNOPF_FAKTOR, self.canvas_rect.center(), self.canvas_rect.center()),
                    Some(1) => self.zoom(1.0 / ZOOM_KNOPF_FAKTOR, self.canvas_rect.center(), self.canvas_rect.center()),
                    Some(2) => self.fit_to_view(),
                    _ => {}
                }
                ui.add_space(6.0);

                // Fang (Punktfang oder Linienfang) und Katasterpunkte
                let snap = zust(AKTIV_FARBEN, self.snap_aktiv);
                let an_aus = |an: bool| if an { "EIN" } else { "AUS" };
                let punkt_an = self.snap_aktiv && self.fangmodus == Fangmodus::Punkt;
                let linie_an = self.snap_aktiv && self.fangmodus == Fangmodus::Linie;
                let punkt_tip = format!("Punktfang: nur Punkte und Eckpunkte fangen, die Linie wird nicht markiert – aktuell {}", an_aus(punkt_an));
                let linie_tip = format!("Linienfang: ganze Linie bzw. Polylinie wählen, Fangpunkt ist der nächste Eckpunkt – aktuell {}", an_aus(linie_an));
                let fang_haupt = if self.fangmodus == Fangmodus::Linie { "fang_linie" } else { "fang_punkt" };
                let pk = zust(AKTIV_FARBEN, self.punkte_sichtbar);
                let pk_tip = format!("Katasterpunkte – aktuell {}", if self.punkte_sichtbar { "EIN" } else { "AUS" });
                let fang = gruppenknopf(
                    ui,
                    "fang",
                    fang_haupt,
                    snap,
                    true,
                    &[
                        eintrag("fang_punkt", zust(AKTIV_FARBEN, punkt_an), &punkt_tip, true),
                        eintrag("fang_linie", zust(AKTIV_FARBEN, linie_an), &linie_tip, true),
                        eintrag("points", pk, &pk_tip, true),
                    ],
                );
                match fang {
                    Some(k @ (0 | 1)) => {
                        // Gewählter Modus: einschalten bzw. umschalten; ein erneuter Klick auf den aktiven Modus schaltet den Fang aus
                        let modus = if k == 0 { Fangmodus::Punkt } else { Fangmodus::Linie };
                        if self.snap_aktiv && self.fangmodus == modus {
                            self.snap_aktiv = false;
                        } else {
                            self.snap_aktiv = true;
                            self.fangmodus = modus;
                        }
                        self.snap_punkt = None;
                        self.status = match (self.snap_aktiv, self.fangmodus) {
                            (false, _) => "Fang ausgeschaltet".to_string(),
                            (true, Fangmodus::Punkt) => "Punktfang: nur Punkte und Eckpunkte".to_string(),
                            (true, Fangmodus::Linie) => "Linienfang: ganze Linie bzw. Polylinie".to_string(),
                        };
                        if frei {
                            let _ = projekt.projektdaten.set_value("Einstellungen", "Snap", if self.snap_aktiv { "Aktiv" } else { "Inaktiv" });
                            let _ = projekt.projektdaten.set_value("Einstellungen", "Fangmodus", if self.fangmodus == Fangmodus::Linie { "Linie" } else { "Punkt" });
                        }
                    }
                    Some(2) => {
                        self.punkte_sichtbar = !self.punkte_sichtbar;
                        if frei {
                            let _ = projekt.projektdaten.set_value("Einstellungen", "Katasterpunkte", if self.punkte_sichtbar { "Aktiv" } else { "Inaktiv" });
                        }
                    }
                    _ => {}
                }
                ui.add_space(6.0);
                // DXF-Darstellung ein/aus, DXF leeren
                let dxf = zust(BLAU_FARBEN, self.dxf_sichtbar);
                let tip = format!("DXF-Darstellung – aktuell {}", if self.dxf_sichtbar { "EIN" } else { "AUS" });
                let dxf_gruppe = gruppenknopf(
                    ui,
                    "dxf",
                    "dxf_toggle",
                    dxf,
                    true,
                    &[eintrag("dxf_toggle", dxf, &tip, true), eintrag("new", farben(BASIS, (200, 205, 225), BASIS_RAND), "DXF leeren", frei)],
                );
                match dxf_gruppe {
                    Some(0) => self.dxf_sichtbar = !self.dxf_sichtbar,
                    Some(1) => self.dialog = Some(Dialog::DxfLeeren),
                    _ => {}
                }
                ui.add_space(6.0);
                // Punkte löschen, Punkt-Index zurücksetzen, Digitalisierung
                let loesch = zust(AKTIV_FARBEN, self.loesch_modus);
                let dig = zust(AKTIV_FARBEN, self.digital_modus);
                let (haupt_symbol, haupt_farben) = if self.digital_modus && !self.loesch_modus { ("digital", dig) } else { ("loeschen", loesch) };
                let bearbeiten = gruppenknopf(
                    ui,
                    "bearbeiten",
                    haupt_symbol,
                    haupt_farben,
                    frei,
                    &[
                        eintrag("loeschen", loesch, "Punkte löschen (Fenster aufziehen)", true),
                        eintrag("index", farben(BASIS, (200, 210, 230), BASIS_RAND), "Punkt-Index zurücksetzen (neu nummerieren)", true),
                        eintrag("digital", dig, "Digitalisierung: Klick → Punkt in KOR/CSV schreiben", true),
                    ],
                );
                match bearbeiten {
                    Some(0) => {
                        self.loesch_modus = !self.loesch_modus;
                        self.status = if self.loesch_modus {
                            "Lösch-Modus: Fenster aufziehen  |  Erneut klicken zum Abbrechen".to_string()
                        } else {
                            "Lösch-Modus beendet.".to_string()
                        };
                    }
                    Some(1) => self.dialog = Some(Dialog::IndexReset),
                    Some(2) => self.digitalisierung_umschalten(projekt),
                    _ => {}
                }
                ui.add_space(6.0);
                if knopf(ui, bild("aufnahme"), farben((40, 70, 110), (180, 210, 255), (25, 50, 85)), "Aufnahmetest: Koordinaten messen & Punkt anfahren (motorisiert)")
                {
                    self.wunsch = Some(Wunsch::Aufnahmetest);
                }
                ui.add_space(6.0);
                // Stationierung und Polarpunkte, Festpunkte übernehmen, Flächenberechnung
                let modul = farben((80, 55, 20), (240, 210, 150), (60, 40, 10));
                let flaeche_farben = zust(AKTIV_FARBEN, self.flaeche.is_some());
                let module = gruppenknopf(
                    ui,
                    "module",
                    "freie_stationierung",
                    modul,
                    frei,
                    &[
                        eintrag("freie_stationierung", modul, "Freie Stationierung", true),
                        eintrag("polarpunkte", modul, "Polarpunkte", true),
                        eintrag("festpunkte", farben((40, 90, 70), (255, 255, 255), (25, 65, 50)), "Gemessene Neupunkte als Festpunkte übernehmen (lokales System)", true),
                        eintrag("flaeche", flaeche_farben, "Flächenberechnung: Eckpunkte im Plan anklicken, Fläche und Protokoll", true),
                    ],
                );
                match module {
                    Some(0) => self.wunsch = Some(Wunsch::FreieStationierung),
                    Some(1) => self.wunsch = Some(Wunsch::Polarpunkte),
                    Some(2) => self.festpunkte_dialog_oeffnen(projekt),
                    Some(3) => self.flaeche_umschalten(),
                    _ => {}
                }
            });
        });
    }

    // ── Aktionen ──────────────────────────────────────────────────────────────

    fn datei_oeffnen(&mut self, projekt: &mut Projekt) {
        let mut dialog = crate::plattform::Dateidialog::new().set_title("DXF-Datei öffnen").add_filter("DXF-Dateien (*.dxf)", &["dxf"]).add_filter("Alle Dateien (*.*)", &["*"]);
        if projekt.einstellungen.projekt_verzeichnis.is_dir() {
            dialog = dialog.set_directory(&projekt.einstellungen.projekt_verzeichnis);
        }
        if let Some(pfad) = dialog.pick_file() {
            self.lade_dxf(projekt, &pfad);
            self.aktualisiere_lokales_system(projekt);
        }
    }

    fn add_import_layer(&mut self, projekt: &Projekt, pfad: &Path, punkte: &[crate::daten::modelle::ImportPunkt]) {
        let name = pfad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let entities: Vec<DxfEntity> = punkte.iter().map(|p| DxfEntity::overlay("Import", Art::Import { nr: p.punkt_nr.clone(), wx: p.r, wy: p.h, hoehe: p.hoehe })).collect();
        match self.import_layer.iter_mut().find(|l| l.name.eq_ignore_ascii_case(&name)) {
            Some(layer) => layer.entities = entities,
            None => self.import_layer.push(ImportLayer { name, entities, sichtbar: true }),
        }
        self.aktualisiere_lokales_system(projekt);
    }

    fn import_kor_csv(&mut self, projekt: &mut Projekt) {
        let Some(datei) = crate::plattform::Dateidialog::new()
            .set_title("KOR- oder CSV-Datei importieren")
            .add_filter("KOR / CSV", &["kor", "csv"])
            .add_filter("KOR-Datei", &["kor"])
            .add_filter("CSV-Datei", &["csv"])
            .add_filter("Alle Dateien", &["*"])
            .pick_file()
        else {
            return;
        };
        let name = datei.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = datei.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let ist_kor_csv = name.to_lowercase().ends_with("-kor.csv");

        let gelesen = if ext == "csv" || ist_kor_csv { lese_csv(&datei) } else { crate::daten::punktlisten::lese_kor_roh(&datei) };
        let mut punkte = match gelesen {
            Ok(p) => p,
            Err(fehler) => {
                self.dialog = Some(Dialog::Hinweis { titel: "Importfehler".into(), text: format!("Fehler beim Lesen:\n{fehler}") });
                return;
            }
        };
        let mut quelle = datei.clone();

        // Auto-Erkennung: Begleit-CSV bevorzugen, wenn sie mindestens ebenso viele Punkte enthält
        if ext == "kor" && !ist_kor_csv {
            let begleit = kor_csv_pfad(&datei);
            if begleit.exists() {
                if let Ok(csv) = lese_csv(&begleit) {
                    if csv.len() >= punkte.len() {
                        punkte = csv;
                        quelle = begleit;
                    }
                }
            }
        }
        self.import_abschliessen(projekt, &quelle, punkte);
    }

    fn import_json(&mut self, projekt: &mut Projekt) {
        let Some(datei) = crate::plattform::Dateidialog::new().set_title("JSON-Datei importieren").add_filter("JSON-Dateien", &["json"]).add_filter("Alle Dateien", &["*"]).pick_file() else {
            return;
        };
        match lese_json(&datei) {
            Ok(p) if p.is_empty() => {
                self.dialog = Some(Dialog::Hinweis { titel: "Import".into(), text: "Keine Punkte in der JSON-Datei gefunden.".into() });
            }
            Ok(p) => self.import_abschliessen(projekt, &datei, p),
            Err(fehler) => {
                self.dialog = Some(Dialog::Hinweis { titel: "Importfehler".into(), text: format!("Fehler beim Lesen:\n{fehler}") });
            }
        }
    }

    fn import_abschliessen(&mut self, projekt: &mut Projekt, quelle: &Path, punkte: Vec<crate::daten::modelle::ImportPunkt>) {
        let (neu, doppelt) = match projekt.importpunkte.add_range(punkte.clone()) {
            Ok(r) => r,
            Err(fehler) => {
                self.dialog = Some(Dialog::Hinweis { titel: "Importfehler".into(), text: format!("Punkte konnten nicht gespeichert werden:\n{fehler}") });
                return;
            }
        };
        self.add_import_layer(projekt, quelle, &punkte);
        self.fit_to_view();
        let name = quelle.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.status = format!("{neu} Punkte importiert aus {name}");
        if doppelt > 0 {
            self.status.push_str(&format!("  ({doppelt} Duplikat(e) übersprungen)"));
        }
    }

    // ── Digitalisierung ───────────────────────────────────────────────────────

    fn digitalisierung_umschalten(&mut self, projekt: &mut Projekt) {
        if self.digital_modus {
            self.digital_modus = false;
            if let Some(kor) = &self.digital_kor_pfad {
                self.status = format!(
                    "Digitalisierung beendet – {} und {} gespeichert",
                    kor_csv_pfad(kor).display(),
                    kor.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                );
            }
            return;
        }
        if self.digital_kor_pfad.is_none() {
            let projekt_dir = projekt.einstellungen.projekt_verzeichnis.clone();
            let datei_name = format!("{}-dig.kor", projekt.einstellungen.projekt_name);
            let kor_pfad = projekt_dir.join(&datei_name);
            if kor_pfad.exists() {
                self.digital_zaehler = naechste_punkt_nr(&kor_pfad);
                self.digital_kor_pfad = Some(kor_pfad);
                self.digital_layer = None;
            } else {
                let mut dialog = crate::plattform::Dateidialog::new()
                    .set_title("Digitalisierte Punkte speichern als …")
                    .add_filter("KOR-Datei", &["kor"])
                    .add_filter("Alle Dateien", &["*"])
                    .set_file_name(&datei_name);
                if projekt_dir.is_dir() {
                    dialog = dialog.set_directory(&projekt_dir);
                }
                let Some(gewaehlt) = dialog.save_file() else {
                    return;
                };
                let jetzt = chrono::Local::now();
                if let Err(e) = datei_speicher::schreibe_text(&gewaehlt, &format!("% Digitalisierte Punkte  {}\n", jetzt.format("%Y-%m-%d %H:%M"))) {
                    self.dialog = Some(Dialog::Hinweis { titel: "Fehler".into(), text: e.to_string() });
                    return;
                }
                let kopf = match crate::daten::kor_csv::erzeuge(&projekt.einstellungen.projekt_name, "Digitalisierung", &jetzt.format("%Y-%m-%d").to_string(), &[]) {
                    Ok(text) => text,
                    Err(e) => {
                        self.dialog = Some(Dialog::Hinweis { titel: "Fehler".into(), text: e.to_string() });
                        return;
                    }
                };
                if let Err(e) = datei_speicher::schreibe_text(&kor_csv_pfad(&gewaehlt), &kopf) {
                    self.dialog = Some(Dialog::Hinweis { titel: "Fehler".into(), text: e.to_string() });
                    return;
                }
                self.digital_zaehler = 1;
                self.digital_kor_pfad = Some(gewaehlt);
                self.digital_layer = None;
            }
        }
        self.digital_modus = true;
        let name = self.digital_kor_pfad.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.status = format!("Digitalisierung aktiv  → {name}  [Klick = Punkt]");
    }

    /// Schreibt einen digitalisierten Punkt parallel in .kor und -kor.csv.
    fn schreibe_digitalisier_punkt(&self, nr: &str, r: f64, h: f64, hoehe: f64, code: &str) -> std::io::Result<()> {
        let Some(kor) = &self.digital_kor_pfad else {
            return Ok(());
        };
        let (x, y, z) = (f(r, 3), f(h, 3), f(hoehe, 3));
        let kor_zeile = format!("{nr:<8}{x:>16}{y:>16}{z:>10}    {code}\n");
        OpenOptions::new().create(true).append(true).open(kor)?.write_all(kor_zeile.as_bytes())?;
        // Angehängt wird mit dem Trennzeichen der Datei (sie kann vor einer Umstellung angelegt worden sein)
        let csv_pfad = kor_csv_pfad(kor);
        let trenner = crate::daten::csv_basis::trenner_der_datei(&csv_pfad, |z| z.to_lowercase().contains("punktnr"));
        let csv_zeile = format!("{}\r\n", crate::daten::csv_basis::zeile([nr, &f(r, 4), &f(h, 4), &f(hoehe, 4), code], trenner));
        OpenOptions::new().create(true).append(true).open(csv_pfad)?.write_all(csv_zeile.as_bytes())
    }

    // ── Zeichenfläche ─────────────────────────────────────────────────────────

    pub(super) fn zeichne_canvas(&mut self, ui: &mut egui::Ui, projekt: &mut Projekt) {
        let (antwort, maler) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = antwort.rect;
        self.canvas_rect = rect;
        self.canvas_groesse = rect.size();
        let ursprung = rect.center();
        maler.rect_filled(rect, 0.0, HINTERGRUND);

        if self.fit_ausstehend {
            self.fit_ausstehend = false;
            self.fit_to_view();
        }
        if self.lokal_zeigen_ausstehend {
            self.lokal_zeigen_ausstehend = false;
            self.zeige_lokales_system();
        }
        if self.loesch_modus && antwort.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        // Flächenberechnung: der Systemzeiger ist auf hellem Plan kaum zu sehen und wird durch ein eigenes Fadenkreuz ersetzt
        let flaeche_zeiger = if self.flaeche.is_some() { antwort.hover_pos() } else { None };
        if flaeche_zeiger.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }

        if self.ist_auswahl() {
            self.verarbeite_auswahl_eingabe(ui, &antwort, ursprung);
        } else if !self.verarbeite_pdf_anker(ui, projekt) {
            self.verarbeite_eingabe(ui, &antwort, projekt, ursprung);
        }

        self.treibe_zoom_animation(ui.ctx());
        // Ändert sich die Ansicht, wird kurz vereinfacht gezeichnet; danach folgt das volle Bild
        let jetzt = std::time::Instant::now();
        if self.letzte_ansicht != (self.scale, self.mitte) {
            self.letzte_ansicht = (self.scale, self.mitte);
            self.bewegung_bis = Some(jetzt + LOD_NACHLAUF);
        }
        self.bewegung_aktiv = self.bewegung_bis.is_some_and(|t| jetzt < t);
        if self.bewegung_aktiv {
            ui.ctx().request_repaint_after(LOD_NACHLAUF + std::time::Duration::from_millis(20));
        }
        // Während der Bewegung ohne Kantenglättung (halbiert die Zahl der Dreiecke)
        let glaetten = !self.bewegung_aktiv;
        ui.ctx().tessellation_options_mut(|o| o.feathering = glaetten);

        let maler = maler.with_clip_rect(rect);
        let a = self.ansicht(ursprung);
        let hat_daten = (self.dxf_sichtbar && !self.entities.is_empty())
            || !self.overlay.is_empty()
            || !self.import_layer.is_empty()
            || !self.neupunkte.is_empty()
            || (self.gnss.aktiv && (self.gnss.pos.is_some() || !self.gnss.punkte.is_empty()))
            || self.hat_auswahl_kandidaten();
        if !hat_daten {
            if self.pdf_mitte.is_some() {
                self.zeichne_pdf_maske(&maler, projekt);
                return;
            }
            maler.text(Pos2::new(rect.center().x - 90.0, rect.center().y - 10.0), Align2::LEFT_TOP, "DXF-Datei öffnen …", FontId::proportional(18.0), Color32::GRAY);
            if self.gnss.aktiv {
                self.zeichne_gnss_info(&maler, rect, projekt);
            } else if !self.ist_auswahl() {
                self.zeichne_standpunkt_info(&maler, rect, projekt);
            }
            return;
        }

        let groesse = rect.size();
        let bewegung = self.bewegung_aktiv;
        let zeichne = |e: &DxfEntity, farbe: Color32, breite: f32, ausgewaehlt: bool| {
            // Während der Bewegung entfallen Beschriftungen
            if bewegung && matches!(e.art, Art::Text { .. } | Art::Marker { .. }) {
                return;
            }
            if self.ist_zeichenbar(e, ursprung, groesse) {
                let (f, b) = if ausgewaehlt { (AUSWAHL_FARBE, 2.0) } else { (farbe, breite) };
                zeichne_entity(e, &maler, &a, f, b, bewegung);
            }
        };

        // DXF-Zeichnung: nur Sichtbares, Umschließungsrechtecke und Farben aus dem Zwischenspeicher
        if self.dxf_sichtbar {
            self.pruefe_zeichen_cache();
            let cache = self.zeichen_cache.borrow();
            let links_oben = a.zu_welt(rect.left_top());
            let rechts_unten = a.zu_welt(rect.right_bottom());
            let rand = SICHT_RAND_PX / self.scale;
            let sicht = Rahmen::neu(links_oben.0 - rand, rechts_unten.1 - rand, rechts_unten.0 + rand, links_oben.1 + rand);
            let klein_px = if bewegung { KLEIN_PX_BEWEGUNG } else { KLEIN_PX };
            for (liste, ist_insert) in [(&cache.linien, false), (&cache.inserts, true)] {
                if ist_insert && !self.punkte_sichtbar {
                    continue;
                }
                for &i in liste {
                    let e = &self.entities[i];
                    if !self.entity_im_bild(e, &cache.bounds[i], &sicht, klein_px, bewegung) {
                        continue;
                    }
                    let ausgewaehlt = self.auswahl == Some(Auswahl::Zeichnung(i)) && self.hebt_ganz_hervor(e);
                    let (f, b) = if ausgewaehlt {
                        (AUSWAHL_FARBE, 2.0)
                    } else {
                        (if ist_insert { STANDARD_LINIE } else { cache.farben[i] }, 1.0)
                    };
                    zeichne_entity(e, &maler, &a, f, b, bewegung);
                }
            }
        }
        if !self.ist_auswahl() && !bewegung && !self.gnss.aktiv {
            self.zeichne_zielstrahlen(&maler, &a, projekt);
        }
        for (e, farbe, auswahl) in self.weitere_entities() {
            zeichne(e, farbe, 1.0, auswahl.is_some() && self.auswahl == auswahl && self.hebt_ganz_hervor(e));
        }
        if !bewegung {
            self.zeichne_transformationspunkte(&maler, &a, projekt);
        }
        self.zeichne_absteckziele(&maler, &a);
        self.zeichne_prisma_live(&maler, &a, projekt);
        if self.gnss.aktiv {
            self.zeichne_gnss(&maler, &a);
        }
        self.zeichne_flaeche(&maler, &a, projekt);
        if let Some(pos) = flaeche_zeiger {
            zeichne_flaechen_zeiger(&maler, pos);
        }
        if self.residuen_sichtbar && !self.ellipsen.is_empty() {
            self.zeichne_ellipsen_massstab(&maler, rect);
        }

        // Auswahlmodus: wählbare Punkte, Rechteck und Polygon; keine Zielrichtung, kein Fadenkreuz
        if self.ist_auswahl() {
            self.zeichne_auswahl(&maler, &a);
            return;
        }

        if self.pdf_mitte.is_some() {
            self.zeichne_pdf_maske(&maler, projekt);
            return;
        }

        if !self.gnss.aktiv {
            self.zeichne_zielrichtung(&maler, &a, projekt);
        }

        // Fadenkreuz
        let kreuz = Stroke::new(1.0, FADENKREUZ_FARBE);
        maler.line_segment([Pos2::new(rect.center().x, rect.top()), Pos2::new(rect.center().x, rect.bottom())], kreuz);
        maler.line_segment([Pos2::new(rect.left(), rect.center().y), Pos2::new(rect.right(), rect.center().y)], kreuz);

        // Snap-Marker
        if let Some((sx, sy)) = self.snap_punkt {
            let sp = a.zu_bildschirm(sx, sy);
            let s = 9.0;
            let stift = Stroke::new(2.0, SNAP_FARBE);
            maler.rect_stroke(Rect::from_center_size(sp, Vec2::splat(s * 2.0)), 0.0, stift, egui::StrokeKind::Middle);
            maler.line_segment([Pos2::new(sp.x - s - 4.0, sp.y), Pos2::new(sp.x - s, sp.y)], stift);
            maler.line_segment([Pos2::new(sp.x + s, sp.y), Pos2::new(sp.x + s + 4.0, sp.y)], stift);
            maler.line_segment([Pos2::new(sp.x, sp.y - s - 4.0), Pos2::new(sp.x, sp.y - s)], stift);
            maler.line_segment([Pos2::new(sp.x, sp.y + s), Pos2::new(sp.x, sp.y + s + 4.0)], stift);
        }

        // Punktfang: statt der ganzen Linie wird nur der gefangene Punkt markiert
        if let (Some(e), Some((px, py))) = (self.auswahl.and_then(|s| self.entity(s)), self.auswahl_punkt)
            && !self.hebt_ganz_hervor(e)
        {
            let p = a.zu_bildschirm(px, py);
            maler.circle_stroke(p, 7.0, Stroke::new(2.5, AUSWAHL_FARBE));
            maler.circle_filled(p, 2.5, AUSWAHL_FARBE);
        }

        // Lösch-Auswahlrechteck
        if let (Some(s), Some(e)) = (self.auswahl_start, self.auswahl_ende) {
            let r = Rect::from_two_pos(s, e);
            if r.width() > 0.0 && r.height() > 0.0 {
                maler.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(210, 0, 0, 55));
                maler.rect_stroke(r, 0.0, Stroke::new(1.5, Color32::from_rgba_unmultiplied(180, 0, 0, 210)), egui::StrokeKind::Middle);
            }
        }

        // Standpunkt und Stationierungsqualität oben links (über allem anderen); im GNSS-Betrieb der GNSS-Status
        if self.gnss.aktiv {
            self.zeichne_gnss_info(&maler, rect, projekt);
        } else {
            self.zeichne_standpunkt_info(&maler, rect, projekt);
        }
    }

    /// Liegt die Entity im sichtbaren Bereich und ist groß genug, um gezeichnet zu werden?
    fn entity_im_bild(&self, e: &DxfEntity, b: &Rahmen, sicht: &Rahmen, klein_px: f64, bewegung: bool) -> bool {
        if ![b.min_x, b.min_y, b.max_x, b.max_y].iter().all(|v| v.is_finite()) {
            return false;
        }
        let mut max_x = b.max_x;
        match &e.art {
            Art::Text { text, hoehe, .. } => {
                if bewegung || hoehe * self.scale < TEXT_MIN_PX {
                    return false;
                }
                // Der Text läuft nach rechts über seinen Ankerpunkt hinaus
                max_x += text.chars().count() as f64 * hoehe.max(TEXT_MIN_ZEICHEN_PX / self.scale) * TEXT_BREITE_FAKTOR;
            }
            Art::Line { .. } | Art::Circle { .. } | Art::Arc { .. } | Art::LwPolyline { .. } => {
                if b.breite().max(b.hoehe()) * self.scale < klein_px {
                    return false;
                }
            }
            _ => {}
        }
        b.min_x <= sicht.max_x && max_x >= sicht.min_x && b.min_y <= sicht.max_y && b.max_y >= sicht.min_y
    }

    /// Maßstabsbalken für die Ellipsen-Skalierung (links unten).
    fn zeichne_ellipsen_massstab(&self, maler: &egui::Painter, rect: Rect) {
        let px_pro_mm = 0.001 * self.ellipsen_skalierung * self.scale;
        if px_pro_mm <= 0.0 {
            return;
        }
        let bar_mm = schoene_balken_mm(80.0 / px_pro_mm);
        let bar_px = (bar_mm * px_pro_mm) as f32;
        if bar_px < 3.0 || bar_px > rect.width() * 0.6 {
            return;
        }
        let text = if bar_mm >= 1.0 { format!("{} mm", de(bar_mm, 0)) } else { format!("{}×0,1 mm", de(bar_mm * 10.0, 1)) };
        let farbe = Color32::from_rgb(20, 80, 200);
        let (x_links, y_mitte) = (rect.left() + 12.0, rect.bottom() - 20.0);
        let text_breite = 7.0 * text.chars().count() as f32;
        let box_w = bar_px + 16.0 + text_breite;
        let box_r = Rect::from_min_size(Pos2::new(x_links - 4.0, y_mitte - 11.0), Vec2::new(box_w, 22.0));
        maler.rect_filled(box_r, 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 210));
        maler.rect_stroke(box_r, 0.0, Stroke::new(1.0, Color32::from_rgb(160, 160, 160)), egui::StrokeKind::Middle);
        let stift = Stroke::new(2.5, farbe);
        maler.line_segment([Pos2::new(x_links, y_mitte), Pos2::new(x_links + bar_px, y_mitte)], stift);
        maler.line_segment([Pos2::new(x_links, y_mitte - 5.0), Pos2::new(x_links, y_mitte + 5.0)], stift);
        maler.line_segment([Pos2::new(x_links + bar_px, y_mitte - 5.0), Pos2::new(x_links + bar_px, y_mitte + 5.0)], stift);
        maler.text(Pos2::new(x_links + bar_px + 6.0, y_mitte), Align2::LEFT_CENTER, text, FontId::proportional(12.0), farbe);
    }

    /// Zwei-Finger-Geste auf dem Touchscreen: Spreizen/Zusammenziehen zoomt um den Mittelpunkt zwischen den Fingern,
    /// gemeinsames Bewegen verschiebt die Grafik. Gibt `true` zurück, solange die Geste läuft.
    pub(super) fn verarbeite_zwei_finger(&mut self, ui: &egui::Ui, antwort: &egui::Response, ursprung: Pos2) -> bool {
        let Some(geste) = ui.input(|i| i.multi_touch()) else {
            return false;
        };
        if !antwort.rect.contains(geste.center_pos) {
            return false;
        }
        // Begonnene Ein-Finger-Aktionen verwerfen (kein Löschrechteck, kein Verschieben des PDF-Rahmens)
        self.auswahl_start = None;
        self.auswahl_ende = None;
        self.pdf_ziehen = false;
        let massstab = self.ansicht(ursprung).scale;
        let d = geste.translation_delta;
        self.mitte[0] -= f64::from(d.x) / massstab;
        self.mitte[1] += f64::from(d.y) / massstab;
        let faktor = f64::from(geste.zoom_delta);
        if faktor.is_finite() && faktor > 0.0 && (faktor - 1.0).abs() > f64::EPSILON {
            self.zoom(faktor, geste.center_pos, ursprung);
        }
        ui.ctx().request_repaint();
        true
    }

    fn verarbeite_eingabe(&mut self, ui: &mut egui::Ui, antwort: &egui::Response, projekt: &mut Projekt, ursprung: Pos2) {
        if self.verarbeite_zwei_finger(ui, antwort, ursprung) {
            return;
        }
        if self.pdf_mitte.is_some() {
            let a = self.ansicht(ursprung);
            if antwort.drag_started() {
                self.pdf_ziehen = ui
                    .input(|i| i.pointer.press_origin())
                    .is_some_and(|pos| self.pdf_rahmen(projekt).is_some_and(|(seite, karte, _)| seite.expand(8.0).contains(pos) && !karte.shrink(8.0).contains(pos)));
            }
            if antwort.dragged_by(egui::PointerButton::Primary) {
                let d = antwort.drag_delta();
                if self.pdf_ziehen {
                    if let Some(m) = &mut self.pdf_mitte {
                        m[0] += f64::from(d.x) / a.scale;
                        m[1] -= f64::from(d.y) / a.scale;
                    }
                } else {
                    self.mitte[0] -= f64::from(d.x) / a.scale;
                    self.mitte[1] += f64::from(d.y) / a.scale;
                }
            }
            if antwort.drag_stopped() {
                self.pdf_ziehen = false;
            }
            if antwort.hovered() {
                let scroll = ui.input(|i| i.raw.events.iter().filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None }).sum::<f32>());
                if scroll != 0.0 {
                    if let Some(pos) = antwort.hover_pos() {
                        self.zoom_animiert(if scroll > 0.0 { ZOOM_RAD_FAKTOR } else { 1.0 / ZOOM_RAD_FAKTOR }, pos, ursprung);
                    }
                }
            }
            return;
        }
        // Löschfenster aufziehen
        if self.loesch_modus {
            if antwort.drag_started() {
                self.auswahl_start = antwort.interact_pointer_pos();
                self.auswahl_ende = self.auswahl_start;
            }
            if antwort.dragged() {
                self.auswahl_ende = antwort.interact_pointer_pos().or(self.auswahl_ende);
            }
            if antwort.drag_stopped() {
                if let (Some(s), Some(e)) = (self.auswahl_start.take(), self.auswahl_ende.take()) {
                    let r = Rect::from_two_pos(s, e);
                    if r.width() > MIN_AUSWAHL_PX && r.height() > MIN_AUSWAHL_PX {
                        let a = self.ansicht(ursprung);
                        let (x1, y1) = a.zu_welt(r.left_top());
                        let (x2, y2) = a.zu_welt(r.right_bottom());
                        self.rechteck_gewaehlt(projekt, Rahmen::neu(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)));
                    }
                }
            }
        } else if antwort.dragged_by(egui::PointerButton::Primary) {
            let d = antwort.drag_delta();
            self.mitte[0] -= f64::from(d.x) / self.scale;
            self.mitte[1] += f64::from(d.y) / self.scale;
        }

        // Mausrad: Zoom oder Ellipsen-Skalierung
        if antwort.hovered() {
            // Rohe Mausrad-Ereignisse: genau ein Zoomschritt pro Raste
            let scroll: f32 = ui.input(|i| {
                i.raw
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                        _ => None,
                    })
                    .sum()
            });
            if scroll != 0.0 {
                let faktor = if scroll > 0.0 { ZOOM_RAD_FAKTOR } else { 1.0 / ZOOM_RAD_FAKTOR };
                if self.residuen_sichtbar && !self.ellipsen.is_empty() {
                    self.setze_ellipsen_skalierung((self.ellipsen_skalierung * faktor).clamp(1e-9, 1e9));
                } else if let Some(pos) = antwort.hover_pos() {
                    self.zoom_animiert(faktor, pos, ursprung);
                }
            }
        }

        // Mausbewegung: Snap und Koordinatenanzeige
        if let Some(pos) = antwort.hover_pos() {
            let a = self.ansicht(ursprung);
            let (wx, wy) = a.zu_welt(pos);
            self.snap_punkt = None;
            if self.snap_aktiv && !self.entities.is_empty() && !self.bewegung_aktiv {
                if let Some(treffer) = self.pick((wx, wy)).and_then(|t| self.entity(t)) {
                    self.snap_punkt = Some(treffer.snap_point(wx, wy));
                }
            }
            if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                let (x, y) = self.snap_punkt.unwrap_or((wx, wy));
                let hinweis = if self.snap_punkt.is_some() { " [SNAP]" } else { "" };
                self.status = if !self.entities.is_empty() && !self.digital_modus {
                    format!("{}{hinweis}   |   Kein Objekt ausgewählt", koordinaten_text(x, y))
                } else {
                    koordinaten_text(x, y)
                };
            }
        } else {
            self.snap_punkt = None;
        }

        // Klick: Auswahl bzw. Digitalisieren
        if antwort.clicked() && !self.loesch_modus {
            if let Some(pos) = antwort.interact_pointer_pos() {
                let a = self.ansicht(ursprung);
                let (wx, wy) = a.zu_welt(pos);
                self.auswahl = self.pick((wx, wy));
                let punkt = match self.auswahl.and_then(|s| self.entity(s)) {
                    Some(e) if self.snap_aktiv => e.snap_point(wx, wy),
                    Some(e) => e.nearest_point(wx, wy),
                    None => (wx, wy),
                };
                self.auswahl_punkt = Some(punkt);
                self.punkt_gewaehlt(projekt, punkt);
            }
        }

        // Rechtsklick: Kontextmenü
        if antwort.secondary_clicked() {
            if let Some(pos) = antwort.interact_pointer_pos() {
                self.kontext_welt = self.ansicht(ursprung).zu_welt(pos);
            }
        }
        let (kx, ky) = self.kontext_welt;
        let import_nr = self.pick((kx, ky)).and_then(|s| self.entity(s)).and_then(|e| match &e.art {
            Art::Import { nr, .. } => Some(nr.clone()),
            _ => None,
        });
        let mut anfahren_wunsch = None;
        antwort.context_menu(|ui| {
            if let Some(nr) = &import_nr {
                if ui.button(format!("Anfahren: {nr}")).on_hover_text("Öffnet den Aufnahmetest und fährt den Punkt gleichen Namens aus dessen Tabelle motorisch an").clicked() {
                    anfahren_wunsch = Some(nr.clone());
                    ui.close();
                }
                ui.separator();
            }
            ui.add_enabled(false, egui::Button::new(format!("R={}  H={}", de(kx, 3), de(ky, 3))));
        });
        if let Some(nr) = anfahren_wunsch {
            self.wunsch = Some(Wunsch::Anfahren(nr));
        }
    }

    /// Wird aufgerufen, wenn ein Punkt per Klick gewählt wurde (PointPicked mit isClick).
    fn punkt_gewaehlt(&mut self, projekt: &Projekt, punkt: (f64, f64)) {
        let (x, y) = punkt;
        if self.flaeche_punkt_gewaehlt(x, y) {
            return;
        }
        if self.digital_modus {
            let mut nr = self.txt_punkt_nr.trim().to_string();
            let code = self.txt_code.trim().to_string();
            if nr.is_empty() {
                nr = self.digital_zaehler.to_string();
            }
            if let Err(fehler) = self.schreibe_digitalisier_punkt(&nr, x, y, 0.0, &code) {
                self.dialog = Some(Dialog::Hinweis { titel: "Fehler".into(), text: format!("Punkt konnte nicht geschrieben werden:\n{fehler}") });
                return;
            }
            let entity = DxfEntity::overlay("Import", Art::Import { nr: nr.clone(), wx: x, wy: y, hoehe: 0.0 });
            match self.digital_layer {
                Some(i) => {
                    if let Some(l) = self.import_layer.get_mut(i) {
                        l.entities.push(entity);
                    }
                }
                None => {
                    self.import_layer.push(ImportLayer { name: "Digitalisierung".into(), entities: vec![entity], sichtbar: true });
                    self.digital_layer = Some(self.import_layer.len() - 1);
                }
            }
            self.status = format!("Dig. {nr}: R={}  H={}{}", de(x, 3), de(y, 3), if code.is_empty() { String::new() } else { format!("  Code={code}") });
            if let Ok(n) = nr.parse::<i32>() {
                self.digital_zaehler = n + 1;
                self.txt_punkt_nr = self.digital_zaehler.to_string();
            }
            return;
        }

        let hinweis = if self.snap_aktiv { " [SNAP]" } else { "" };
        let Some(auswahl) = self.auswahl else {
            self.status = if self.entities.is_empty() { koordinaten_text(x, y) } else { format!("{}{hinweis}   |   Kein Objekt ausgewählt", koordinaten_text(x, y)) };
            return;
        };
        let Some(entity) = self.entity(auswahl) else {
            return;
        };
        let status = format!("{}{hinweis}   |   {}", koordinaten_text(x, y), entity.info());

        // Punktnummer aus der gewählten Entity ins Eingabefeld übernehmen
        let index = self.punkt_index.as_ref();
        let nr = match &entity.art {
            Art::Import { nr, .. } | Art::Marker { nr, .. } => Some(nr.clone()),
            Art::Standpunkt(p) | Art::Neupunkt(p) => Some(p.punkt_nr.clone()),
            Art::Gemessen(e) => Some(e.punkt_nr.clone()),
            Art::Insert { x, y, .. } | Art::Point { x, y } => index.and_then(|i| i.get_punkt_nr(*x, *y)).map(str::to_string),
            Art::Circle { cx, cy, .. } => index.and_then(|i| i.get_punkt_nr(*cx, *cy)).map(str::to_string),
            // Linie: Nummer genau des gefangenen Endpunkts (audit.md D2); ein Punkt im Linieninneren hat keine Nummer
            Art::Line { .. } => index.and_then(|i| i.get_punkt_nr(x, y)).map(str::to_string),
            _ => None,
        };
        let hoehe = match &entity.art {
            Art::Import { hoehe, .. } => *hoehe,
            Art::Standpunkt(p) | Art::Neupunkt(p) => p.hoehe,
            _ => 0.0,
        };
        self.status = status;
        let nr = nr.filter(|n| !n.is_empty());
        if let Some(nr) = &nr {
            self.txt_punkt_nr.clone_from(nr);
        }
        // GNSS-Betrieb: Soll für Einpassung oder Absteckung, kein Messdatendialog
        if self.gnss.aktiv {
            self.gnss_punkt_gewaehlt(projekt, x, y, nr, hoehe);
            return;
        }
        // Abstecken-Modus: der gewählte Punkt wird Absteckziel
        if self.absteckung.is_some() {
            if self.dialog.is_none() {
                self.setze_absteckziel(projekt, x, y, nr, hoehe);
            }
            return;
        }
        // Der Dialog ist im Original modal: Klicks bei offenem Dialog öffnen keinen neuen
        if self.dialog.is_none() {
            if !projekt.hat_aktive_aufstellung() {
                self.dialog = Some(Dialog::Hinweis {
                    titel: "Kein Standpunkt".into(),
                    text: "Bitte zuerst über „Neuer Stp“ (oben links) einen Standpunkt anlegen oder fortsetzen.".into(),
                });
                return;
            }
            self.oeffne_messdaten_dialog(projekt, x, y, nr.as_deref().unwrap_or(""), hoehe);
        }
    }

    // ── Löschen per Fenster ───────────────────────────────────────────────────

    fn rechteck_gewaehlt(&mut self, projekt: &Projekt, r: Rahmen) {
        let im_rahmen = |x: f64, y: f64| x >= r.min_x && x <= r.max_x && y >= r.min_y && y <= r.max_y;
        let feldbuch: Vec<String> = projekt.feldbuchpunkte.punkte().iter().filter(|p| im_rahmen(p.r, p.h)).map(|p| p.punkt_nr.clone()).collect();
        // Vollständiger Schlüssel mit AufstellungId; Rohdaten ohne Koordinate sind nicht wählbar (audit.md D1)
        let neu: Vec<NeupunktSchluessel> = projekt.neupunkte.schluessel_wo(im_rahmen);
        let importiert: Vec<String> = projekt.importpunkte.punkte().iter().filter(|p| im_rahmen(p.r, p.h)).map(|p| p.punkt_nr.clone()).collect();
        let gesamt = feldbuch.len() + neu.len() + importiert.len();
        if gesamt == 0 {
            self.status = "Keine Punkte im markierten Bereich.".to_string();
            return;
        }
        let liste = |titel: &str, nummern: Vec<&String>| -> String {
            if nummern.is_empty() {
                return String::new();
            }
            let n = nummern.len();
            let namen: Vec<&str> = nummern.iter().take(LOESCH_LISTE_MAX).map(|s| s.as_str()).collect();
            format!("{titel} ({n}):  {}{}\n", namen.join(", "), if n > LOESCH_LISTE_MAX { " …" } else { "" })
        };
        let text = format!(
            "{gesamt} Punkt(e) löschen?\n\n{}{}{}",
            liste("Feldbuchpunkte", feldbuch.iter().collect()),
            liste("Neupunkte", neu.iter().map(|s| &s.punkt_nr).collect()),
            liste("Importpunkte", importiert.iter().collect()),
        );
        self.dialog = Some(Dialog::Loeschen { text, anzahl: gesamt, ziele: LoeschZiele { feldbuch, neupunkte: neu, importpunkte: importiert } });
    }

    fn loesche(&mut self, projekt: &mut Projekt, anzahl: usize, ziele: LoeschZiele) {
        let _ = anzahl;
        let mut teile: Vec<String> = Vec::new();
        let mut fehler: Vec<String> = Vec::new();
        // Erst löschen, dann nur tatsächlich Gelöschtes protokollieren (audit.md D1/Q1)
        let mut geloescht_fb: &[String] = &[];
        let mut geloescht_np: &[NeupunktSchluessel] = &[];
        let mut geloescht_imp: &[String] = &[];
        if !ziele.feldbuch.is_empty() {
            let nrs: std::collections::HashSet<&str> = ziele.feldbuch.iter().map(String::as_str).collect();
            match projekt.feldbuchpunkte.remove_where(|p| nrs.contains(p.punkt_nr.as_str())) {
                Ok(n) => {
                    teile.push(format!("FB:{n}"));
                    geloescht_fb = &ziele.feldbuch;
                }
                Err(e) => fehler.push(format!("Feldbuchpunkte: {e}")),
            }
            self.baue_overlay(projekt);
        }
        if !ziele.neupunkte.is_empty() {
            match projekt.neupunkte.entferne(&ziele.neupunkte) {
                Ok(n) => {
                    teile.push(format!("NP:{n}"));
                    geloescht_np = &ziele.neupunkte;
                }
                Err(e) => fehler.push(format!("Neupunkte: {e}")),
            }
            self.baue_neupunkte_overlay(projekt);
        }
        if !ziele.importpunkte.is_empty() {
            let nrs: std::collections::HashSet<&str> = ziele.importpunkte.iter().map(String::as_str).collect();
            match projekt.importpunkte.remove_where(|p| nrs.contains(p.punkt_nr.as_str())) {
                Ok(n) => {
                    teile.push(format!("Imp:{n}"));
                    geloescht_imp = &ziele.importpunkte;
                }
                Err(e) => fehler.push(format!("Importpunkte: {e}")),
            }
            if let Some(layer) = self.import_layer.iter_mut().find(|l| l.name.eq_ignore_ascii_case(IMPORT_LAYER_NAME)) {
                layer.entities.clear();
            }
            self.baue_import_overlay(projekt);
        }
        self.protokolliere_loeschen(projekt, geloescht_fb, geloescht_np, geloescht_imp);
        self.loesch_modus = false;
        let gesamt = geloescht_fb.len() + geloescht_np.len() + geloescht_imp.len();
        self.status = format!("{gesamt} Punkt(e) gelöscht ({}).", teile.join(" "));
        protokoll::log("LÖSCH", &format!("{gesamt} Punkte gelöscht ({})", teile.join(" ")));
        if !fehler.is_empty() {
            let text = format!("Nicht alles konnte gelöscht werden; diese Bestände sind unverändert:\n{}", fehler.join("\n"));
            protokoll::log("LÖSCH", &text);
            self.status.push_str("  ⚠ Löschfehler");
            self.dialog = Some(Dialog::Hinweis { titel: "Löschen unvollständig".into(), text });
        }
    }

    /// Schreibt je tatsächlich gelöschtem Punkt eine Zeile GELOESCHT ins Messprotokoll; Neupunkte mit Bezug auf ihre Messung.
    fn protokolliere_loeschen(&self, projekt: &Projekt, feldbuch: &[String], neupunkte: &[NeupunktSchluessel], importpunkte: &[String]) {
        use crate::daten::messprotokoll::{self as mp, Eintrag, Ereignis};
        let e = &projekt.einstellungen;
        let eintraege = if mp::pfad(e).exists() { mp::lese(&mp::pfad(e)).unwrap_or_default() } else { Vec::new() };
        for s in neupunkte {
            let mut z = Eintrag::neu(Ereignis::Geloescht)
                .punkt(&s.punkt_nr, crate::daten::messdaten::TYP_NEUPUNKT, "")
                .quelle(mp::QUELLE_HAND)
                .bezug(mp::letzte_messung(&eintraege, &s.aufstellung_id, &s.punkt_nr, crate::daten::messdaten::TYP_NEUPUNKT))
                .text("Neupunkt im DXF-Viewer gelöscht");
            z.aufstellung_id.clone_from(&s.aufstellung_id);
            z.standpunkt_nr.clone_from(&s.standpunkt_nr);
            mp::protokolliere(e, z);
        }
        for (liste, art) in [(feldbuch, "Feldbuchpunkt"), (importpunkte, "Importpunkt")] {
            for nr in liste {
                mp::protokolliere(e, Eintrag::neu(Ereignis::Geloescht).punkt(nr, "", "").quelle(mp::QUELLE_HAND).text(format!("{art} im DXF-Viewer gelöscht")));
            }
        }
    }

    // ── Festpunkte ────────────────────────────────────────────────────────────

    fn festpunkte_dialog_oeffnen(&mut self, projekt: &Projekt) {
        let zeilen: Vec<FestpunktZeile> = projekt
            .festpunkt_kandidaten()
            .into_iter()
            .map(|e| {
                let vorhanden = projekt.festpunkt_existiert(&e.punkt_nr);
                FestpunktZeile { ergebnis: e, gewaehlt: !vorhanden, vorhanden }
            })
            .collect();
        self.dialog = Some(Dialog::Festpunkte { zeilen, rueckfrage: None, fehler: String::new() });
    }

    // ── Dialoge ───────────────────────────────────────────────────────────────

    pub(super) fn zeichne_dialog(&mut self, ctx: egui::Context, projekt: &mut Projekt, geraet: &mut Geraet) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let dialog = match dialog {
            Dialog::Hinweis { titel, text } if titel.to_lowercase().contains("fehler") => Dialog::Fehler { titel, text },
            d @ (Dialog::Standpunkt(_) | Dialog::IhKorrektur { .. } | Dialog::Aufstellungspruefung { .. } | Dialog::Kontrolle(_)) => {
                self.dialog = self.zeichne_standpunkt_dialog(&ctx, projekt, geraet, d);
                return;
            }
            Dialog::Gnss(d) => {
                // die Rückfrage kann selbst einen neuen Dialog öffnen (z. B. 2. Belegung nach „Trotzdem übernehmen“)
                if let Some(offen) = self.zeichne_gnss_dialog(&ctx, projekt, *d) {
                    self.dialog = Some(Dialog::Gnss(Box::new(offen)));
                }
                return;
            }
            anderer => anderer,
        };
        let fenster = |titel: &str| egui::Window::new(titel.to_string()).vscroll(true).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO);
        match dialog {
            Dialog::Fehler { titel, text } => {
                let mut offen = true;
                let mut schliessen = false;
                egui::Window::new(&titel).vscroll(true)
                    .id(egui::Id::unique("dxf_fehlerfenster"))
                    .open(&mut offen)
                    .collapsible(false)
                    .resizable(true)
                    .default_width(640.0)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(egui::Frame::window(&ctx.style_of(egui::Theme::Light)).fill(Color32::from_rgb(255, 247, 247)))
                    .show(&ctx, |ui| {
                        ui.label(RichText::new("Der Vorgang konnte nicht abgeschlossen werden.").strong().size(17.0).color(Color32::from_rgb(160, 30, 30)));
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical().id_salt("dxf_fehlertext").max_height(360.0).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(&text).size(15.0).color(Color32::from_rgb(25, 25, 25))).wrap());
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Fehlermeldung kopieren").clicked() {
                                ui.ctx().copy_text(format!("{titel}\n\n{text}"));
                            }
                            if ui.button("Schließen").clicked() {
                                schliessen = true;
                            }
                        });
                    });
                if offen && !schliessen {
                    self.dialog = Some(Dialog::Fehler { titel, text });
                }
            }
            Dialog::Hinweis { titel, text } => {
                let mut offen = true;
                fenster(&titel).show(&ctx, |ui| {
                    ui.label(&text);
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() {
                        offen = false;
                    }
                });
                if offen {
                    self.dialog = Some(Dialog::Hinweis { titel, text });
                }
            }
            Dialog::DxfLeeren => {
                let mut antwort = None;
                fenster("DXF leeren").show(&ctx, |ui| {
                    ui.label("Die aktuelle DXF-Datei aus dem Viewer entfernen?\n(Datei auf der Festplatte bleibt erhalten.)");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Ja").clicked() {
                            antwort = Some(true);
                        }
                        if ui.button("Nein").clicked() {
                            antwort = Some(false);
                        }
                    });
                });
                match antwort {
                    Some(true) => {
                        self.entities.clear();
                        *self.zeichen_cache.borrow_mut() = ZeichenCache::default();
                        self.marker.clear();
                        self.punkt_index = None;
                        self.dxf_pfad.clear();
                        self.auswahl = None;
                        self.status = "DXF-Inhalt geleert.".to_string();
                        self.aktualisiere_lokales_system(projekt);
                    }
                    Some(false) => {}
                    None => self.dialog = Some(Dialog::DxfLeeren),
                }
            }
            Dialog::IndexReset => {
                let mut antwort = None;
                fenster("Punkt-Index zurücksetzen").show(&ctx, |ui| {
                    ui.label(
                        "Alle DXF-Punkte erhalten neue Nummern.\n\n\
                         Bereits erstellte Protokolle, Messdaten und\n\
                         Stationierungen können dadurch nicht mehr den\n\
                         richtigen Punkten zugeordnet werden!\n\n\
                         Dies sollte nur getan werden, wenn noch keine\n\
                         Messungen mit den aktuellen Punktnummern\n\
                         durchgeführt wurden.",
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let abbrechen = egui::Button::new(egui::RichText::new("Abbrechen").strong().color(Color32::WHITE))
                            .fill(Color32::from_rgb(52, 100, 175))
                            .min_size(Vec2::new(120.0, 30.0));
                        if ui.add(abbrechen).clicked() {
                            antwort = Some(false);
                        }
                        let reset =
                            egui::Button::new(egui::RichText::new("Zurücksetzen").color(Color32::WHITE)).fill(Color32::from_rgb(180, 50, 40)).min_size(Vec2::new(140.0, 30.0));
                        if ui.add(reset).clicked() {
                            antwort = Some(true);
                        }
                    });
                });
                match antwort {
                    Some(true) => self.punkt_index_zuruecksetzen(projekt),
                    Some(false) => {}
                    None => self.dialog = Some(Dialog::IndexReset),
                }
            }
            Dialog::Prisma { auswahl, konstante } => self.zeichne_prisma_dialog(&ctx, projekt, auswahl, konstante),
            Dialog::DxfExport { massstab, symbol, text } => self.zeichne_export_dialog(&ctx, projekt, massstab, symbol, text),
            Dialog::Messdaten(d) => self.zeichne_messdaten_dialog(&ctx, projekt, geraet, d),
            Dialog::Standpunkt(_) | Dialog::IhKorrektur { .. } | Dialog::Aufstellungspruefung { .. } | Dialog::Kontrolle(_) | Dialog::Gnss(_) => {}
            Dialog::Loeschen { text, anzahl, ziele } => {
                let mut antwort = None;
                fenster("Punkte löschen").show(&ctx, |ui| {
                    ui.label(&text);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Nein").clicked() {
                            antwort = Some(false);
                        }
                        if ui.button("Ja").clicked() {
                            antwort = Some(true);
                        }
                    });
                });
                match antwort {
                    Some(true) => self.loesche(projekt, anzahl, ziele),
                    Some(false) => {}
                    None => self.dialog = Some(Dialog::Loeschen { text, anzahl, ziele }),
                }
            }
            Dialog::Festpunkte { mut zeilen, mut rueckfrage, mut fehler } => {
                let mut schliessen = false;
                let mut uebernehmen = false;
                let mut bestaetigt = false;
                fenster("Neupunkte als Festpunkte übernehmen").show(&ctx, |ui| {
                    ui.set_width(520.0);
                    if zeilen.is_empty() {
                        ui.label("Es sind keine gemessenen Neupunkte mit Koordinaten vorhanden.");
                    } else {
                        ui.label(
                            "Die gewählten Koordinaten werden als feste Anschlusspunkte nach Feldbuchpunkte.json \
                             kopiert (Quelle „Lokal“) und ändern sich danach nicht mehr automatisch.",
                        );
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            for z in &mut zeilen {
                                let e = &z.ergebnis;
                                let hoehe = if e.ist_3d { f(e.hoehe, 3) } else { "-".to_string() };
                                let text = format!(
                                    "{:<8} {:<6} R {:>12}  H {:>12}  Hoehe {:>9}{}",
                                    e.punkt_nr,
                                    e.standpunkt_nr,
                                    f(e.r, 3),
                                    f(e.h, 3),
                                    hoehe,
                                    if z.vorhanden { "   [bereits Festpunkt]" } else { "" }
                                );
                                ui.checkbox(&mut z.gewaehlt, egui::RichText::new(text).monospace());
                            }
                        });
                    }
                    if !fehler.is_empty() {
                        ui.colored_label(Color32::RED, &fehler);
                    }
                    if let Some(frage) = &rueckfrage {
                        ui.separator();
                        ui.label(frage);
                        ui.horizontal(|ui| {
                            if ui.button("Nein").clicked() {
                                rueckfrage = None;
                            }
                            if ui.button("Ja").clicked() {
                                bestaetigt = true;
                            }
                        });
                    } else {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let hat = !zeilen.is_empty();
                            if ui.add_enabled(hat, egui::Button::new("Alle wählen")).clicked() {
                                zeilen.iter_mut().for_each(|z| z.gewaehlt = true);
                            }
                            if ui.add_enabled(hat, egui::Button::new("Keine")).clicked() {
                                zeilen.iter_mut().for_each(|z| z.gewaehlt = false);
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Abbrechen").clicked() {
                                    schliessen = true;
                                }
                                if ui.add_enabled(hat, egui::Button::new("Übernehmen")).clicked() {
                                    uebernehmen = true;
                                }
                            });
                        });
                    }
                });

                if uebernehmen {
                    let gewaehlt: Vec<&FestpunktZeile> = zeilen.iter().filter(|z| z.gewaehlt).collect();
                    if gewaehlt.is_empty() {
                        schliessen = true;
                    } else {
                        let mut gesehen = std::collections::HashSet::new();
                        let doppelt: Vec<&str> = gewaehlt.iter().map(|z| z.ergebnis.punkt_nr.as_str()).filter(|nr| !gesehen.insert(*nr)).collect();
                        if !doppelt.is_empty() {
                            fehler = format!(
                                "Folgende Punktnummern sind mehrfach (von verschiedenen Standpunkten) gewählt: {}. \
                                 Bitte je Nummer nur einen Punkt wählen.",
                                doppelt.join(", ")
                            );
                        } else {
                            fehler.clear();
                            let ersetzen: Vec<&str> = gewaehlt.iter().filter(|z| projekt.festpunkt_existiert(&z.ergebnis.punkt_nr)).map(|z| z.ergebnis.punkt_nr.as_str()).collect();
                            if ersetzen.is_empty() {
                                bestaetigt = true;
                            } else {
                                let nummern = ersetzen.iter().take(10).copied().collect::<Vec<_>>().join(", ");
                                rueckfrage = Some(format!(
                                    "{} Festpunkt(e) sind bereits vorhanden und werden mit den aktuellen Koordinaten \
                                     überschrieben:\n{nummern}{}\n\nFortfahren?",
                                    ersetzen.len(),
                                    if ersetzen.len() > 10 { ", …" } else { "" }
                                ));
                            }
                        }
                    }
                }
                if bestaetigt {
                    let liste: Vec<NeupunktErgebnis> = zeilen.iter().filter(|z| z.gewaehlt).map(|z| z.ergebnis.clone()).collect();
                    match projekt.festpunkte_uebernehmen(&liste) {
                        Ok(erg) => {
                            self.status = format!("Festpunkte übernommen: {} neu, {} ersetzt (Feldbuchpunkte.json).", erg.neu, erg.ersetzt);
                            self.baue_overlay(projekt);
                        }
                        Err(e) => {
                            self.dialog = Some(Dialog::Hinweis { titel: "Festpunkte".into(), text: format!("Übernahme fehlgeschlagen:\n{e}") });
                        }
                    }
                    schliessen = true;
                }
                if !schliessen && self.dialog.is_none() {
                    self.dialog = Some(Dialog::Festpunkte { zeilen, rueckfrage, fehler });
                }
            }
        }
    }
}

/// Pfad der Begleit-CSV zu einer .kor-Datei.
fn kor_csv_pfad(kor: &Path) -> PathBuf {
    let stamm = kor.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    kor.with_file_name(format!("{stamm}-kor.csv"))
}

/// Nächste freie Punktnummer aus einer bestehenden KOR-Datei.
fn naechste_punkt_nr(kor: &Path) -> i32 {
    let Ok(text) = std::fs::read_to_string(kor) else {
        return 1;
    };
    let max =
        text.lines().filter(|z| !z.starts_with('%') && !z.trim().is_empty()).filter_map(|z| z.chars().take(8).collect::<String>().trim().parse::<i32>().ok()).max().unwrap_or(0);
    if max > 0 { max + 1 } else { 1 }
}

/// Nächstliegender „schöner" Wert für den Ellipsen-Maßstabsbalken [mm].
fn schoene_balken_mm(roh: f64) -> f64 {
    const SCHOEN: [f64; 13] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
    SCHOEN.iter().copied().min_by(|a, b| (roh - a).abs().total_cmp(&(roh - b).abs())).unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linie(x1: f64, y1: f64, x2: f64, y2: f64) -> DxfEntity {
        DxfEntity { layer: "0".into(), farbe: None, art: Art::Line { x1, y1, x2, y2 } }
    }

    #[test]
    fn nur_sichtbare_und_ausreichend_grosse_entities_werden_gezeichnet() {
        let mut v = DxfViewer::default();
        v.scale = 1.0;
        let sicht = Rahmen::neu(0.0, 0.0, 100.0, 100.0);
        let im_bild = linie(10.0, 10.0, 50.0, 20.0);
        let draussen = linie(500.0, 500.0, 600.0, 520.0);
        let winzig = linie(10.0, 10.0, 10.2, 10.2);
        let rahmen = |e: &DxfEntity| e.bounds();
        assert!(v.entity_im_bild(&im_bild, &rahmen(&im_bild), &sicht, KLEIN_PX, false));
        assert!(!v.entity_im_bild(&draussen, &rahmen(&draussen), &sicht, KLEIN_PX, false));
        assert!(!v.entity_im_bild(&winzig, &rahmen(&winzig), &sicht, KLEIN_PX, false));
        // Eine lange Linie, die den Bildausschnitt kreuzt, bleibt erhalten
        let quer = linie(-1000.0, 50.0, 1000.0, 50.0);
        assert!(v.entity_im_bild(&quer, &rahmen(&quer), &sicht, KLEIN_PX, false));
        // Mittelgroße Linie: normal sichtbar, in der Bewegung entfällt sie
        let mittel = linie(10.0, 10.0, 11.5, 10.0);
        assert!(v.entity_im_bild(&mittel, &rahmen(&mittel), &sicht, KLEIN_PX, false));
        assert!(!v.entity_im_bild(&mittel, &rahmen(&mittel), &sicht, KLEIN_PX_BEWEGUNG, true));
    }

    #[test]
    fn punktfang_faengt_nur_eckpunkte_linienfang_die_ganze_polylinie() {
        let mut v = DxfViewer::default();
        v.scale = 1.0;
        v.dxf_sichtbar = true;
        let pl = DxfEntity { layer: "0".into(), farbe: None, art: Art::LwPolyline { punkte: vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], geschlossen: false } };
        v.entities = vec![pl];
        // Vorgabe: Punktfang
        assert!(v.snap_aktiv && v.fangmodus == Fangmodus::Punkt);
        // Klick mitten auf die Kante: im Punktfang kein Treffer, nahe am Eckpunkt schon
        assert_eq!(v.pick((50.0, 1.0)), None);
        assert_eq!(v.pick((99.0, 2.0)), Some(Auswahl::Zeichnung(0)));
        assert!(!v.hebt_ganz_hervor(&v.entities[0]), "im Punktfang wird nur der Punkt markiert");
        // Linienfang: die Kante wird getroffen und die Polylinie als Ganzes markiert
        v.fangmodus = Fangmodus::Linie;
        assert_eq!(v.pick((50.0, 1.0)), Some(Auswahl::Zeichnung(0)));
        assert!(v.hebt_ganz_hervor(&v.entities[0]));
        // Punkte (z. B. Grenzpunkte) werden im Punktfang weiter ganz markiert
        let punkt = DxfEntity { layer: "0".into(), farbe: None, art: Art::Point { x: 5.0, y: 5.0 } };
        v.fangmodus = Fangmodus::Punkt;
        assert!(v.hebt_ganz_hervor(&punkt));
    }

    #[test]
    fn texte_haben_mindesthoehe_und_fehlen_in_der_bewegung() {
        let mut v = DxfViewer::default();
        v.scale = 10.0;
        let sicht = Rahmen::neu(0.0, 0.0, 100.0, 100.0);
        let text = |hoehe: f64| DxfEntity { layer: "0".into(), farbe: None, art: Art::Text { x: 50.0, y: 50.0, hoehe, text: "Haus".into() } };
        let gross = text(1.0);
        let klein = text(0.2);
        assert!(v.entity_im_bild(&gross, &gross.bounds(), &sicht, KLEIN_PX, false));
        assert!(!v.entity_im_bild(&gross, &gross.bounds(), &sicht, KLEIN_PX, true));
        assert!(!v.entity_im_bild(&klein, &klein.bounds(), &sicht, KLEIN_PX, false));
        // Text links neben dem Bild, der in den Ausschnitt hineinragt
        let ragt_hinein = DxfEntity { layer: "0".into(), farbe: None, art: Art::Text { x: -5.0, y: 50.0, hoehe: 1.0, text: "Langer Text".into() } };
        let rand_links = Rahmen::neu(-2.0, 0.0, 100.0, 100.0);
        assert!(v.entity_im_bild(&ragt_hinein, &ragt_hinein.bounds(), &rand_links, KLEIN_PX, false));
    }

    #[test]
    fn weiches_zoomen_erreicht_das_ziel_und_haelt_den_ankerpunkt() {
        let ctx = egui::Context::default();
        let mut v = DxfViewer::default();
        v.scale = 2.0;
        v.mitte = [100.0, 200.0];
        let (ursprung, maus) = (Pos2::new(400.0, 300.0), Pos2::new(500.0, 250.0));
        let anker_vorher = v.ansicht(ursprung).zu_welt(maus);
        v.zoom_animiert(2.0, maus, ursprung);
        v.zoom_animiert(2.0, maus, ursprung);
        // Das Ziel addiert sich (4-facher Zoom), erreicht wird es in endlich vielen Bildern
        let mut schritte = 0;
        while v.zoom_ziel.is_some() && schritte < 500 {
            v.treibe_zoom_animation(&ctx);
            schritte += 1;
        }
        assert!(v.zoom_ziel.is_none(), "Animation endet nicht");
        assert!((v.scale - 8.0).abs() < 1e-6, "Maßstab {}", v.scale);
        let anker_nachher = v.ansicht(ursprung).zu_welt(maus);
        assert!((anker_vorher.0 - anker_nachher.0).abs() < 1e-6 && (anker_vorher.1 - anker_nachher.1).abs() < 1e-6);
    }

    #[test]
    fn fremde_massstabsaenderung_bricht_die_animation_ab() {
        let ctx = egui::Context::default();
        let mut v = DxfViewer::default();
        v.scale = 1.0;
        v.zoom_animiert(4.0, Pos2::ZERO, Pos2::ZERO);
        v.scale = 0.5; // z. B. „Alles zeigen"
        v.treibe_zoom_animation(&ctx);
        assert!(v.zoom_ziel.is_none());
        assert_eq!(v.scale, 0.5);
    }

    #[test]
    fn begleit_csv_pfad() {
        assert_eq!(kor_csv_pfad(Path::new("C:/p/punkte.kor")), Path::new("C:/p/punkte-kor.csv"));
    }

    #[test]
    fn naechste_nummer_aus_kor() {
        let dir = std::env::temp_dir().join(format!("fb-kor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pfad = dir.join("x.kor");
        std::fs::write(&pfad, "% Kopf\n1             10.000          20.000     0.000    \n7             11.000          21.000     0.000    A\n").unwrap();
        assert_eq!(naechste_punkt_nr(&pfad), 8);
        assert_eq!(naechste_punkt_nr(&dir.join("fehlt.kor")), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn balken_waehlt_naechsten_schoenen_wert() {
        assert_eq!(schoene_balken_mm(4.0), 5.0);
        assert_eq!(schoene_balken_mm(0.12), 0.1);
        assert_eq!(schoene_balken_mm(5000.0), 1000.0);
    }

    #[test]
    fn massstab_wird_geruendet() {
        assert_eq!(schoen_runden(7.4), 7);
        assert_eq!(schoen_runden(486.0), 490);
        assert_eq!(schoen_runden(2431.0), 2450);
        assert_eq!(schoen_runden(12_345.0), 12_300);
    }
}
