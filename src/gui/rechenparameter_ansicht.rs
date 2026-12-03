// Zweck:    Bearbeitung der Rechenparameter (Fehlergrenzen, Maßstab, Gewichtung, Zentrierfehler, GNSS-Einpassung)
// Hardware: keine
// Autor:    Johann Gerner

use eframe::egui;

use crate::daten::csv_basis;
use crate::daten::projekt::Projekt;
use crate::gui::bildschirmtastatur;
use crate::daten::rechenparameter::{CsvTrenner, DXF_GROESSE_BEREICH_MM, DXF_MASSSTAB_BEREICH, GnssParameter, RobotikParameter};
use crate::gnss::einpassung::{EinpassMethode, GnssBezug, HoehenEinpassung};
use crate::rechnen::polar::MassstabModus;

/// Größte Schrittweite der Zahlenfelder.
const SCHRITT: f64 = 0.1;

/// Maske der Rechenparameter.
#[derive(Default)]
pub struct RechenparameterAnsicht {
    status: String,
    /// Eingabefeld des eigenen CSV-Trennzeichens (auch während der Eingabe leer oder ungültig).
    csv_zeichen: Option<String>,
}

impl RechenparameterAnsicht {
    pub fn zeichne(&mut self, ui: &mut egui::Ui, projekt: &mut Projekt) {
        ui.heading("Rechenparameter");
        let p = &mut projekt.rechenparameter.params;

        let hoehe = (ui.available_height() - 72.0).max(80.0);
        // Seitlicher Scrollbalken immer sichtbar (auch am Toughpad ohne Maus)
        egui::ScrollArea::vertical()
            .id_salt("rechenparameter_bereiche")
            .max_height(hoehe)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
        ui.columns(3, |spalten| {
            {
                let ui = &mut spalten[0];
                bereich(ui, "Fehlergrenzen und Qualitätsprüfung", egui::Color32::from_rgb(65, 105, 155), |ui| {
                    zahl(ui, "Fehlergrenze Winkel [cc]", &mut p.fehlergrenze_cc_winkel);
                    zahl(ui, "Fehlergrenze Strecke [mm]", &mut p.fehlergrenze_mm_strecke);
                    zahl(ui, "Fehlergrenze Höhe [mm]", &mut p.fehlergrenze_mm_hoehe);
                    zahl(ui, "s0-Grenze Auto-Match [mm]", &mut p.fehlergrenze_mm_s0_auto_match);
                });
                bereich(ui, "Stationierung und Standardabweichung", egui::Color32::from_rgb(55, 120, 80), |ui| {
                    ui.label("Freier Maßstab (Helmert-Näherung, nicht ausgeglichen)");
                    ui.checkbox(&mut p.freier_massstab, "");
                    ui.end_row();
                    ui.label("3D-Berechnung");
                    ui.checkbox(&mut p.berechnung_3d, "");
                    ui.end_row();

                    ui.label("Standardabweichung");
                    egui::ComboBox::from_id_salt("sigma")
                        .selected_text(p.sigma_bez())
                        .show_ui(ui, |ui| {
                            for faktor in 1..=3 {
                                let text = if faktor == 1 { "s₀".to_string() } else { format!("{faktor}·s₀") };
                                ui.selectable_value(&mut p.sigma_faktor, faktor, text);
                            }
                        });
                    ui.end_row();

                });
                bereich(ui, "Polarpunkte – Maßstab", egui::Color32::from_rgb(135, 85, 155), |ui| {
                    ui.label("Polar: Maßstab");
                    egui::ComboBox::from_id_salt("massstab")
                        .selected_text(p.polar_massstab_modus.name())
                        .show_ui(ui, |ui| {
                            for modus in [MassstabModus::Eins, MassstabModus::Berechnet, MassstabModus::Vorgegeben] {
                                ui.selectable_value(&mut p.polar_massstab_modus, modus, modus.name());
                            }
                        });
                    ui.end_row();
                    ui.label("Polar: vorgegebener Maßstab");
                    ui.add(egui::DragValue::new(&mut p.polar_massstab_wert).speed(1e-6).fixed_decimals(6));
                    ui.end_row();
                    ui.label("Polar: Quelle des Maßstabs");
                    bildschirmtastatur::text_feld(&ui.text_edit_singleline(&mut p.polar_massstab_quelle));
                    ui.end_row();
                });
                csv_bereich(ui, &mut p.csv_trenner, &mut self.csv_zeichen);
            }
            {
                let ui = &mut spalten[1];
                bereich(ui, "Gewichtung und Zentrierfehler", egui::Color32::from_rgb(155, 105, 35), |ui| {
                    ui.label("Gewichtung naher Ziele");
                    ui.checkbox(&mut p.gewichtung_nahe_ziele, "");
                    ui.end_row();
                    zahl(ui, "Zentrierfehler Ziel [mm]", &mut p.zentrierfehler_ziel_mm);
                    zahl(ui, "Zentrierfehler Standpunkt [mm]", &mut p.zentrierfehler_standpunkt_mm);
                });
                bereich(ui, "DXF-Viewer – DXF-Export", egui::Color32::from_rgb(60, 100, 160), |ui| {
                    ui.label("Zielmaßstab 1 :");
                    ui.add(
                        egui::DragValue::new(&mut p.dxf.massstab)
                            .range(DXF_MASSSTAB_BEREICH.0..=DXF_MASSSTAB_BEREICH.1)
                            .speed(10.0)
                            .fixed_decimals(0),
                    );
                    ui.end_row();
                    ui.label("Symbolgröße auf dem Papier [mm]");
                    ui.add(
                        egui::DragValue::new(&mut p.dxf.symbol_mm)
                            .range(DXF_GROESSE_BEREICH_MM.0..=DXF_GROESSE_BEREICH_MM.1)
                            .speed(0.1)
                            .fixed_decimals(1),
                    );
                    ui.end_row();
                    ui.label("Textgröße auf dem Papier [mm]");
                    ui.add(
                        egui::DragValue::new(&mut p.dxf.text_mm)
                            .range(DXF_GROESSE_BEREICH_MM.0..=DXF_GROESSE_BEREICH_MM.1)
                            .speed(0.1)
                            .fixed_decimals(1),
                    );
                    ui.end_row();
                });
                bereich(ui, "DXF-Viewer – Flächenberechnung", egui::Color32::from_rgb(0, 130, 150), |ui| {
                    ui.label("Füllfarbe der Fläche");
                    ui.color_edit_button_srgb(&mut p.flaeche_farbe);
                    ui.end_row();
                    ui.label("Grafik im Protokoll");
                    ui.checkbox(&mut p.flaeche_grafik_im_protokoll, "Lageplan mit Punktnummern ergänzen");
                    ui.end_row();
                });
            }
            {
                let ui = &mut spalten[2];
                bereich(ui, "DXF-Viewer – Vektor-PDF", egui::Color32::from_rgb(40, 120, 135), |ui| {
                    ui.label("Papierformat");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut p.pdf.querformat, false, "A4 Hochformat");
                        ui.radio_value(&mut p.pdf.querformat, true, "A4 Querformat");
                    });
                    ui.end_row();
                    ui.label("Ausgabemaßstab 1 :");
                    ui.add(egui::DragValue::new(&mut p.pdf.massstab).range(1.0..=1_000_000.0).speed(1.0).fixed_decimals(0));
                    ui.end_row();
                    ui.label("Unterer Seitenrand [mm]");
                    ui.add(egui::DragValue::new(&mut p.pdf.rand_mm).range(0.0..=50.0).speed(0.5).fixed_decimals(1));
                    ui.end_row();
                    ui.label("Mindestlinienbreite [mm]");
                    ui.add(egui::DragValue::new(&mut p.pdf.linie_min_mm).range(0.25..=10.0).speed(0.05).fixed_decimals(2));
                    ui.end_row();
                    ui.label("Mindestgröße Punktsymbole [mm]");
                    ui.add(egui::DragValue::new(&mut p.pdf.symbol_min_mm).range(2.0..=20.0).speed(0.1).fixed_decimals(1))
                        .on_hover_text("Äußere Gesamtgröße, bei Kreissymbolen der Durchmesser.");
                    ui.end_row();
                    ui.label("Maßstabsleiste");
                    ui.label("Wird immer mit ausgegeben");
                    ui.end_row();
                });
                bereich(ui, "Absteckung (DXF-Viewer)", egui::Color32::from_rgb(170, 70, 40), |ui| {
                    zahl(ui, "Toleranz Lage (längs/quer) [mm]", &mut p.absteck_toleranz_lage_mm);
                    zahl(ui, "Toleranz Höhe [mm]", &mut p.absteck_toleranz_hoehe_mm);
                });
                robotik_bereich(ui, &mut p.robotik);
                gnss_bereich(ui, &mut p.gnss);
            }
        });
        ui.label("PDF-Ausschnitt im DXF-Viewer einschalten. Mindestgrößen gelten auf dem Papier.");
        });

        // Das Trennzeichen gilt sofort für alle danach geschriebenen CSV-Dateien
        projekt.rechenparameter.wende_an();
        ui.add_space(8.0);
        if ui.button("Speichern").clicked() {
            self.status = match projekt.rechenparameter.speichern() {
                Ok(()) => "Gespeichert.".to_string(),
                Err(fehler) => format!("Fehler beim Speichern: {fehler}"),
            };
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
}

fn bereich(ui: &mut egui::Ui, titel: &str, farbe: egui::Color32, inhalt: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(
            230 + farbe.r() / 12,
            230 + farbe.g() / 12,
            230 + farbe.b() / 12,
        ))
        .stroke(egui::Stroke::new(1.0, farbe))
        .corner_radius(5.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(egui::RichText::new(titel).strong().color(farbe));
            ui.add_space(4.0);
            egui::Grid::new(titel).num_columns(2).spacing([12.0, 6.0]).show(ui, inhalt);
        });
    ui.add_space(8.0);
}

/// Trennzeichen der geschriebenen CSV-Dateien: eigenes Zeichen, Leerzeichen oder Tab.
fn csv_bereich(ui: &mut egui::Ui, trenner: &mut CsvTrenner, eingabe: &mut Option<String>) {
    bereich(ui, "CSV-Dateien", egui::Color32::from_rgb(90, 90, 90), |ui| {
        ui.label("Trennzeichen");
        ui.horizontal(|ui| {
            let eigenes = match *trenner {
                CsvTrenner::Zeichen(_) => *trenner,
                _ => CsvTrenner::default(),
            };
            ui.radio_value(trenner, eigenes, "Zeichen");
            if let CsvTrenner::Zeichen(c) = *trenner {
                let text = eingabe.get_or_insert_with(|| c.to_string());
                let feld = ui.add(egui::TextEdit::singleline(text).desired_width(28.0).char_limit(1).font(egui::TextStyle::Monospace));
                bildschirmtastatur::text_feld(&feld);
                // Übernommen wird nur ein zulässiges Zeichen; sonst bleibt das bisherige
                match text.chars().next() {
                    Some(neu) if csv_basis::trenner_zulaessig(neu) && !neu.is_whitespace() => *trenner = CsvTrenner::Zeichen(neu),
                    _ if !feld.has_focus() => *text = trenner.zeichen().to_string(),
                    _ => {}
                }
            } else {
                *eingabe = None;
            }
            ui.radio_value(trenner, CsvTrenner::Leerzeichen, "Leerzeichen");
            ui.radio_value(trenner, CsvTrenner::Tab, "Tab");
        })
        .response
        .on_hover_text("Gilt für neu geschriebene CSV-Dateien. An vorhandene Dateien wird mit deren Trennzeichen angehängt. Beim Lesen wird das Trennzeichen erkannt.");
        ui.end_row();
    });
}

/// Vorgaben der GNSS-Messung: Koordinatenbezug, Einpassung, Kontrollen, Absteckung.
fn gnss_bereich(ui: &mut egui::Ui, g: &mut GnssParameter) {
    bereich(ui, "GNSS – Einpassung und Absteckung", egui::Color32::from_rgb(20, 95, 80), |ui| {
        ui.label("Koordinatenbezug");
        egui::ComboBox::from_id_salt("gnss_bezug").selected_text(g.bezug.anzeige()).show_ui(ui, |ui| {
            for b in GnssBezug::ALLE {
                ui.selectable_value(&mut g.bezug, b, b.anzeige());
            }
        });
        ui.end_row();
        ui.label("Einpassung Lage");
        egui::ComboBox::from_id_salt("gnss_methode").selected_text(g.methode.anzeige()).show_ui(ui, |ui| {
            for m in EinpassMethode::ALLE {
                ui.selectable_value(&mut g.methode, m, m.anzeige());
            }
        });
        ui.end_row();
        ui.label("Einpassung Höhe");
        egui::ComboBox::from_id_salt("gnss_hoehe").selected_text(g.hoehe.anzeige()).show_ui(ui, |ui| {
            for h in HoehenEinpassung::ALLE {
                ui.selectable_value(&mut g.hoehe, h, h.anzeige());
            }
        });
        ui.end_row();
        ui.label("Ampel Residuen grün/gelb/rot [cm]");
        ui.horizontal(|ui| {
            for wert in [&mut g.ampel_gruen_cm, &mut g.ampel_gelb_cm, &mut g.ampel_rot_cm] {
                ui.add(egui::DragValue::new(wert).range(0.1..=100.0).speed(SCHRITT).fixed_decimals(1));
            }
        });
        ui.end_row();
        ganzzahl(ui, "T-Punkt: Epochen", &mut g.tpunkt_epochen);
        zahl(ui, "T-Punkt: Mindestdauer [s]", &mut g.tpunkt_sekunden);
        zahl(ui, "Kontrollpunkt: Grenze Lage [mm]", &mut g.kontrolle_lage_mm);
        zahl(ui, "Kontrollpunkt: Grenze Höhe [mm]", &mut g.kontrolle_hoehe_mm);
        zahl(ui, "Puffer um die T-Punkte [%]", &mut g.extrapolation_prozent);
        ganzzahl(ui, "Absteckung: Epochen der Messung", &mut g.absteck_epochen);
        zahl(ui, "Absteckung: Mindestweg für Gehrichtung [m]", &mut g.ausrichtung_min_m);
        ganzzahl(ui, "Absteckung: Epochen stabil in Toleranz", &mut g.stabil_epochen);
        ui.label("Absteckung: Ton bei Toleranz");
        ui.checkbox(&mut g.annaeherungston, "");
        ui.end_row();
        ui.label("Absteckung: Klickton nach Abstand");
        ui.checkbox(&mut g.annaeherung_klick, "");
        ui.end_row();
        zahl(ui, "2. Belegung: Mindestabstand [min]", &mut g.zweitbelegung_min);
        zahl(ui, "2. Belegung: Grenze Lage [mm]", &mut g.zweitbelegung_lage_mm);
        zahl(ui, "2. Belegung: Grenze Höhe [mm]", &mut g.zweitbelegung_hoehe_mm);
        ui.label("Kontrollpunkt nach dem Verbinden vorschlagen");
        ui.checkbox(&mut g.sitzungskontrolle, "");
        ui.end_row();
        ui.label("UBX-Rohdaten im Projekt mitschreiben");
        ui.checkbox(&mut g.rohdaten, "").on_hover_text("Ordner GNSS im Projektverzeichnis, eine Datei je Sitzung");
        ui.end_row();
        zahl(ui, "Linienaufnahme: Punktabstand [m]", &mut g.linie_abstand_m);
        zahl(ui, "Linienaufnahme: Zeittakt [s] (0 = aus)", &mut g.linie_zeit_s);
        zahl(ui, "Satellitenvorhersage: Elevationsmaske [°]", &mut g.vorhersage_maske_grad);
    });
}

/// Vorgaben der Zielverfolgung.
fn robotik_bereich(ui: &mut egui::Ui, r: &mut RobotikParameter) {
    bereich(ui, "Zielverfolgung (Leica iCR70)", egui::Color32::from_rgb(120, 60, 130), |ui| {
        for (text, wert) in [
            ("Messen aus laufender Streckenmessung (schnell, wie iCON)", &mut r.dauermessung),
            ("ATR vor jeder Messung ohne LOCK", &mut r.atr_vor_messung),
            ("Mit LOCK: auf Stillstand warten", &mut r.stillstand_warten),
            ("Nach Verbindungsabbruch weiterverfolgen", &mut r.weiterverfolgen),
            ("Warnung bei Zielsprung", &mut r.sprungwarnung),
            ("Absteckung: selbst anfahren", &mut r.anfahren_automatisch),
            ("Absteckung: Klickton nach Abstand", &mut r.annaeherung_klick),
        ] {
            ui.label(text);
            ui.checkbox(wert, "");
            ui.end_row();
        }
        zahl(ui, "Stillstand: Streuung Lage [mm]", &mut r.stillstand_lage_mm);
        zahl(ui, "Stillstand: Streuung Höhe [mm]", &mut r.stillstand_hoehe_mm);
        ui.label("Messungen je Punkt (Mittel)");
        ui.add(egui::DragValue::new(&mut r.anzahl).range(1..=20));
        ui.end_row();
        ui.label("Tracking anhalten nach [min] (0 = nie)");
        ui.add(egui::DragValue::new(&mut r.pause_min).range(0..=60));
        ui.end_row();
        ui.label("Codes der Grenzpunkte");
        bildschirmtastatur::text_feld(&ui.add(egui::TextEdit::singleline(&mut r.grenzpunkt_codes).desired_width(150.0)));
        ui.end_row();
    });
}

fn ganzzahl(ui: &mut egui::Ui, bezeichnung: &str, wert: &mut usize) {
    ui.label(bezeichnung);
    ui.add(egui::DragValue::new(wert).range(1..=3600).speed(1.0));
    ui.end_row();
}

fn zahl(ui: &mut egui::Ui, bezeichnung: &str, wert: &mut f64) {
    ui.label(bezeichnung);
    ui.add(egui::DragValue::new(wert).speed(SCHRITT).fixed_decimals(1));
    ui.end_row();
}
