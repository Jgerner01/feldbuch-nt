// Zweck:    Bearbeitung der Rechenparameter (Fehlergrenzen, Maßstab, Gewichtung, Zentrierfehler, GNSS-Einpassung)
// Hardware: keine
// Autor:    Johann Gerner

use eframe::egui;

use crate::daten::csv_basis;
use crate::daten::projekt::Projekt;
use crate::gui::bildschirmtastatur;
use crate::daten::rechenparameter::{CsvTrenner, DXF_GROESSE_BEREICH_MM, DXF_MASSSTAB_BEREICH, GnssParameter, Rechenparameter, RobotikParameter};
use crate::gnss::einpassung::{EinpassMethode, GnssBezug, HoehenEinpassung};
use crate::rechnen::polar::MassstabModus;

/// Größte Schrittweite der Zahlenfelder.
const SCHRITT: f64 = 0.1;
/// Höchstzahl der Spalten im Normalfall und bei Fenstern über Full HD.
const SPALTEN_NORMAL: usize = 3;
const SPALTEN_GROSS: usize = 4;
/// Ab dieser Fensterbreite [Bildpunkte] ist die vierspaltige Darstellung erlaubt (Full HD).
const FULLHD_BREITE_PX: f32 = 1920.0;
/// Rundungsreserve beim Vergleich mit der Full-HD-Breite (Skalierung als Gleitkommazahl) [Bildpunkte].
const FULLHD_TOLERANZ_PX: f32 = 2.0;
/// Geschätzte Höhe einer Tabellenzeile, solange die Bereiche noch nicht gemessen sind [Punkte].
const ZEILE_SCHAETZUNG: f32 = 24.0;
/// Zusätzliche Breite, bevor auf mehr Spalten umgeschaltet wird (verhindert Hin- und Herspringen) [Punkte].
const HYSTERESE: f32 = 24.0;
/// So viel darf ein Bereich in der Probe über die Spalte hinausragen, ohne als überlappend zu gelten [Punkte].
const UEBERSTAND_TOLERANZ: f32 = 0.5;
/// So oft wird nach dem Öffnen neu geprüft, bis die Tabellen ihre Spaltenbreiten kennen.
const PROBEN_ANLAUF: u32 = 3;
/// Platz unter den Bereichen für Hinweis, Speichern-Knopf und Status [Punkte].
const PLATZ_UNTEN: f32 = 72.0;
/// Innenabstand, Rahmen und Abstand unter einem Bereich [Punkte].
const BEREICH_RAND: f32 = 8.0;
const BEREICH_ABSTAND: f32 = 8.0;
/// Breite, ab der Beschriftungen umbrechen, und Breite der Auswahllisten und Textfelder [Punkte]. Damit bleibt jeder
/// Bereich schmal genug für drei Spalten ab etwa 1200 Punkten Fensterbreite (Toughpad mit 100 %, Full HD mit 150 %).
const TEXT_SPALTE_MAX: f32 = 180.0;
const AUSWAHL_BREITE: f32 = 120.0;
/// Startgröße des Fensters: so breit wie drei Spalten, höchstens der Bildschirm abzüglich Rand [Punkte].
const FENSTER_START: egui::Vec2 = egui::Vec2::new(1200.0, 760.0);
const FENSTER_RAND: f32 = 40.0;

/// Bereiche der Maske in Lesereihenfolge (sie werden in dieser Reihenfolge auf die Spalten verteilt).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bereich {
    Fehlergrenzen,
    Stationierung,
    Polar,
    Gewichtung,
    Csv,
    DxfExport,
    Flaeche,
    Pdf,
    Absteckung,
    Robotik,
    Gnss,
}

const BEREICHE: [Bereich; 11] = [
    Bereich::Fehlergrenzen,
    Bereich::Stationierung,
    Bereich::Polar,
    Bereich::Gewichtung,
    Bereich::Csv,
    Bereich::DxfExport,
    Bereich::Flaeche,
    Bereich::Pdf,
    Bereich::Absteckung,
    Bereich::Robotik,
    Bereich::Gnss,
];

impl Bereich {
    /// Zeilenzahl als Schätzung der Höhe, solange der Bereich noch nicht gezeichnet wurde.
    fn zeilen_schaetzung(self) -> f32 {
        match self {
            Self::Fehlergrenzen => 5.0,
            Self::Stationierung | Self::Polar | Self::Gewichtung | Self::DxfExport => 4.0,
            Self::Csv => 2.0,
            Self::Flaeche | Self::Absteckung => 3.0,
            Self::Pdf => 7.0,
            Self::Robotik => 13.0,
            Self::Gnss => 25.0,
        }
    }
}

/// Gemessene Größe eines Bereichs [Punkte]: Breite (größer als die Spalte, wenn er übersteht) und Höhe samt Abstand.
#[derive(Clone, Copy, Debug, Default)]
struct Masse {
    breite: f32,
    hoehe: f32,
}

/// Maske der Rechenparameter.
#[derive(Default)]
pub struct RechenparameterAnsicht {
    status: String,
    /// Eingabefeld des eigenen CSV-Trennzeichens (auch während der Eingabe leer oder ungültig).
    csv_zeichen: Option<String>,
    /// Größen der Bereiche aus dem letzten Bild (Index wie `BEREICHE`).
    masse: [Option<Masse>; BEREICHE.len()],
    /// Zuletzt gewählte Spaltenzahl (0 = noch keine).
    spalten: usize,
    /// Breite, für die die Spaltenzahl zuletzt geprüft wurde, und Zahl der bisherigen Prüfungen.
    geprueft_fuer: Option<f32>,
    proben: u32,
}

impl RechenparameterAnsicht {
    /// Startgröße des Fensters: Platz für drei Spalten, aber nie größer als der Bildschirm.
    pub fn fenstergroesse(ctx: &egui::Context) -> egui::Vec2 {
        let bildschirm = ctx.content_rect().size() - egui::Vec2::splat(FENSTER_RAND);
        FENSTER_START.min(bildschirm).max(egui::Vec2::splat(FENSTER_RAND))
    }

    pub fn zeichne(&mut self, ui: &mut egui::Ui, projekt: &mut Projekt) {
        ui.heading("Rechenparameter");
        let p = &mut projekt.rechenparameter.params;

        let hoehe = (ui.available_height() - PLATZ_UNTEN).max(80.0);
        // Seitlicher Scrollbalken immer sichtbar (auch am Toughpad ohne Maus)
        egui::ScrollArea::vertical()
            .id_salt("rechenparameter_bereiche")
            .max_height(hoehe)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
                let anzahl = self.spaltenzahl(ui, p);
                let hoehen: Vec<f32> = BEREICHE
                    .iter()
                    .zip(&self.masse)
                    .map(|(b, m)| m.map_or(b.zeilen_schaetzung() * ZEILE_SCHAETZUNG, |m| m.hoehe))
                    .collect();
                let gruppen = verteile(&hoehen, anzahl);
                let (masse, csv_zeichen) = (&mut self.masse, &mut self.csv_zeichen);
                ui.columns(anzahl, |spalten| {
                    for (spalte, bereiche) in spalten.iter_mut().zip(&gruppen) {
                        for &i in bereiche {
                            masse[i] = Some(zeichne_bereich(spalte, BEREICHE[i], p, csv_zeichen));
                        }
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

    /// Ein- bis dreispaltig, über Full HD bis vierspaltig: die höchste Spaltenzahl, bei der kein Bereich über seine
    /// Spalte hinausragt. Geprüft wird unsichtbar und nur, wenn sich die Breite ändert.
    fn spaltenzahl(&mut self, ui: &egui::Ui, p: &mut Rechenparameter) -> usize {
        let breite = ui.available_width();
        let anlauf = self.proben < PROBEN_ANLAUF;
        if !anlauf && self.geprueft_fuer.is_some_and(|b| (b - breite).abs() < UEBERSTAND_TOLERANZ) {
            return self.spalten;
        }
        let ctx = ui.ctx().clone();
        let hoechstens = if ctx.content_rect().width() * ctx.pixels_per_point() > FULLHD_BREITE_PX + FULLHD_TOLERANZ_PX { SPALTEN_GROSS } else { SPALTEN_NORMAL };
        let abstand = ui.spacing().item_spacing.x;
        let spaltenbreite = |anzahl: usize| {
            // Mehr Spalten als bisher erst mit etwas Reserve (nicht beim Öffnen)
            let verfuegbar = if !anlauf && self.spalten > 0 && anzahl > self.spalten { breite - HYSTERESE } else { breite };
            (verfuegbar - abstand * (anzahl - 1) as f32) / anzahl as f32
        };
        // Im Anlauf werden alle Spaltenzahlen geprüft, damit jede Probetabelle ihre Spaltenbreiten kennenlernt
        let passend: Vec<bool> = (1..=hoechstens).map(|n| (n == 1 && !anlauf) || passt_in_spalte(ui, spaltenbreite(n), n, p, anlauf)).collect();
        let anzahl = (1..=hoechstens).rev().find(|n| passend[n - 1]).unwrap_or(1);
        self.spalten = anzahl;
        self.geprueft_fuer = Some(breite);
        self.proben = self.proben.saturating_add(1);
        if self.proben < PROBEN_ANLAUF {
            ctx.request_repaint();
        }
        anzahl
    }
}

/// Passen alle Bereiche ohne Überstand in eine Spalte dieser Breite? Sie werden dazu in einem losgelösten,
/// unsichtbaren Bereich angeordnet, der den sichtbaren Aufbau nicht beeinflusst. Mit `alle` werden auch nach dem
/// ersten Überstand die übrigen Bereiche angeordnet.
fn passt_in_spalte(ui: &egui::Ui, spaltenbreite: f32, anzahl: usize, p: &mut Rechenparameter, alle: bool) -> bool {
    let start = ui.cursor().min;
    let mut eingabe = None;
    let mut passt = true;
    for (i, b) in BEREICHE.iter().enumerate() {
        let rahmen = egui::Rect::from_min_size(start, egui::vec2(spaltenbreite, f32::INFINITY));
        let builder = egui::UiBuilder::new().max_rect(rahmen).layer_id(ui.layer_id()).sizing_pass().invisible();
        let mut probe = egui::Ui::new(ui.ctx().clone(), ui.scope_id().with(("rechenparameter_probe", anzahl, i)), builder);
        passt &= zeichne_bereich(&mut probe, *b, p, &mut eingabe).breite <= spaltenbreite + UEBERSTAND_TOLERANZ;
        if !passt && !alle {
            break;
        }
    }
    passt
}

/// Verteilt die Bereiche in ihrer Reihenfolge so auf `anzahl` Spalten, dass die höchste Spalte möglichst niedrig ist.
/// Liefert je Spalte die Indizes der Bereiche.
fn verteile(hoehen: &[f32], anzahl: usize) -> Vec<Vec<usize>> {
    let n = hoehen.len();
    let anzahl = anzahl.clamp(1, n.max(1));
    let summe = |a: usize, b: usize| hoehen[a..b].iter().sum::<f32>();
    // beste[k][i]: kleinste Höhe der höchsten Spalte, wenn die ersten i Bereiche auf k Spalten verteilt sind
    let mut beste = vec![vec![f32::INFINITY; n + 1]; anzahl + 1];
    let mut schnitt = vec![vec![0usize; n + 1]; anzahl + 1];
    beste[0][0] = 0.0;
    for k in 1..=anzahl {
        for i in 0..=n {
            for j in 0..=i {
                let wert = beste[k - 1][j].max(summe(j, i));
                if wert < beste[k][i] {
                    beste[k][i] = wert;
                    schnitt[k][i] = j;
                }
            }
        }
    }
    let mut gruppen = vec![Vec::new(); anzahl];
    let mut ende = n;
    for k in (1..=anzahl).rev() {
        let anfang = schnitt[k][ende];
        gruppen[k - 1] = (anfang..ende).collect();
        ende = anfang;
    }
    gruppen
}

fn zeichne_bereich(ui: &mut egui::Ui, b: Bereich, p: &mut Rechenparameter, csv_zeichen: &mut Option<String>) -> Masse {
    match b {
        Bereich::Fehlergrenzen => bereich(ui, "Fehlergrenzen und Qualitätsprüfung", egui::Color32::from_rgb(65, 105, 155), |ui| {
            zahl(ui, "Fehlergrenze Winkel [cc]", &mut p.fehlergrenze_cc_winkel);
            zahl(ui, "Fehlergrenze Strecke [mm]", &mut p.fehlergrenze_mm_strecke);
            zahl(ui, "Fehlergrenze Höhe [mm]", &mut p.fehlergrenze_mm_hoehe);
            zahl(ui, "s0-Grenze Auto-Match [mm]", &mut p.fehlergrenze_mm_s0_auto_match);
        }),
        Bereich::Stationierung => bereich(ui, "Stationierung und Standardabweichung", egui::Color32::from_rgb(55, 120, 80), |ui| {
            ui.label("Freier Maßstab (Helmert-Näherung, nicht ausgeglichen)");
            ui.checkbox(&mut p.freier_massstab, "");
            ui.end_row();
            ui.label("3D-Berechnung");
            ui.checkbox(&mut p.berechnung_3d, "");
            ui.end_row();
            ui.label("Standardabweichung");
            auswahl(ui, |ui| egui::ComboBox::from_id_salt("sigma").width(AUSWAHL_BREITE).truncate().selected_text(p.sigma_bez()).show_ui(ui, |ui| {
                for faktor in 1..=3 {
                    let text = if faktor == 1 { "s₀".to_string() } else { format!("{faktor}·s₀") };
                    ui.selectable_value(&mut p.sigma_faktor, faktor, text);
                }
            }));
            ui.end_row();
        }),
        Bereich::Polar => bereich(ui, "Polarpunkte – Maßstab", egui::Color32::from_rgb(135, 85, 155), |ui| {
            ui.label("Polar: Maßstab");
            auswahl(ui, |ui| egui::ComboBox::from_id_salt("massstab").width(AUSWAHL_BREITE).truncate().selected_text(p.polar_massstab_modus.name()).show_ui(ui, |ui| {
                for modus in [MassstabModus::Eins, MassstabModus::Berechnet, MassstabModus::Vorgegeben] {
                    ui.selectable_value(&mut p.polar_massstab_modus, modus, modus.name());
                }
            }));
            ui.end_row();
            ui.label("Polar: vorgegebener Maßstab");
            ui.add(egui::DragValue::new(&mut p.polar_massstab_wert).speed(1e-6).fixed_decimals(6));
            ui.end_row();
            ui.label("Polar: Quelle des Maßstabs");
            bildschirmtastatur::text_feld(&ui.add(egui::TextEdit::singleline(&mut p.polar_massstab_quelle).desired_width(AUSWAHL_BREITE)));
            ui.end_row();
        }),
        Bereich::Gewichtung => bereich(ui, "Gewichtung und Zentrierfehler", egui::Color32::from_rgb(155, 105, 35), |ui| {
            ui.label("Gewichtung naher Ziele");
            ui.checkbox(&mut p.gewichtung_nahe_ziele, "");
            ui.end_row();
            zahl(ui, "Zentrierfehler Ziel [mm]", &mut p.zentrierfehler_ziel_mm);
            zahl(ui, "Zentrierfehler Standpunkt [mm]", &mut p.zentrierfehler_standpunkt_mm);
        }),
        Bereich::Csv => csv_bereich(ui, &mut p.csv_trenner, csv_zeichen),
        Bereich::DxfExport => bereich(ui, "DXF-Viewer – DXF-Export", egui::Color32::from_rgb(60, 100, 160), |ui| {
            ui.label("Zielmaßstab 1 :");
            ui.add(egui::DragValue::new(&mut p.dxf.massstab).range(DXF_MASSSTAB_BEREICH.0..=DXF_MASSSTAB_BEREICH.1).speed(10.0).fixed_decimals(0));
            ui.end_row();
            ui.label("Symbolgröße auf dem Papier [mm]");
            ui.add(egui::DragValue::new(&mut p.dxf.symbol_mm).range(DXF_GROESSE_BEREICH_MM.0..=DXF_GROESSE_BEREICH_MM.1).speed(0.1).fixed_decimals(1));
            ui.end_row();
            ui.label("Textgröße auf dem Papier [mm]");
            ui.add(egui::DragValue::new(&mut p.dxf.text_mm).range(DXF_GROESSE_BEREICH_MM.0..=DXF_GROESSE_BEREICH_MM.1).speed(0.1).fixed_decimals(1));
            ui.end_row();
        }),
        Bereich::Flaeche => bereich(ui, "DXF-Viewer – Flächenberechnung", egui::Color32::from_rgb(0, 130, 150), |ui| {
            ui.label("Füllfarbe der Fläche");
            ui.color_edit_button_srgb(&mut p.flaeche_farbe);
            ui.end_row();
            ui.label("Grafik im Protokoll");
            ui.checkbox(&mut p.flaeche_grafik_im_protokoll, "Lageplan mit Punktnummern ergänzen");
            ui.end_row();
        }),
        Bereich::Pdf => bereich(ui, "DXF-Viewer – Vektor-PDF", egui::Color32::from_rgb(40, 120, 135), |ui| {
            ui.label("Papierformat");
            ui.vertical(|ui| {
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
        }),
        Bereich::Absteckung => bereich(ui, "Absteckung (DXF-Viewer)", egui::Color32::from_rgb(170, 70, 40), |ui| {
            zahl(ui, "Toleranz Lage (längs/quer) [mm]", &mut p.absteck_toleranz_lage_mm);
            zahl(ui, "Toleranz Höhe [mm]", &mut p.absteck_toleranz_hoehe_mm);
        }),
        Bereich::Robotik => robotik_bereich(ui, &mut p.robotik),
        Bereich::Gnss => gnss_bereich(ui, &mut p.gnss),
    }
}

/// Zeichnet einen Bereich über die volle Spaltenbreite; liefert seine belegte Breite (größer als die Spalte, wenn
/// der Inhalt übersteht) und seine Höhe.
fn bereich(ui: &mut egui::Ui, titel: &str, farbe: egui::Color32, inhalt: impl FnOnce(&mut egui::Ui)) -> Masse {
    let rahmen = egui::Frame::new()
        .fill(egui::Color32::from_rgb(
            230 + farbe.r() / 12,
            230 + farbe.g() / 12,
            230 + farbe.b() / 12,
        ))
        .stroke(egui::Stroke::new(1.0, farbe))
        .corner_radius(5.0)
        .inner_margin(BEREICH_RAND)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(egui::RichText::new(titel).strong().color(farbe));
            ui.add_space(4.0);
            // Lange Beschriftungen brechen um; Eingabefelder, die nicht umbrechen können, machen den Bereich breiter.
            // Ohne feste Spaltenzahl erhält keine Tabellenspalte die Restbreite, ein Überstand wird so sichtbar.
            egui::Grid::new(titel).spacing([12.0, 6.0]).max_col_width(TEXT_SPALTE_MAX).show(ui, inhalt);
        });
    ui.add_space(BEREICH_ABSTAND);
    Masse { breite: rahmen.response.rect.width(), hoehe: rahmen.response.rect.height() + BEREICH_ABSTAND }
}

/// Auswahlliste mit begrenzter Breite: egui kürzt den angezeigten Text erst an der verfügbaren Breite.
fn auswahl<R>(ui: &mut egui::Ui, inhalt: impl FnOnce(&mut egui::Ui) -> R) {
    ui.scope(|ui| {
        ui.set_max_width(AUSWAHL_BREITE);
        inhalt(ui);
    });
}

/// Trennzeichen der geschriebenen CSV-Dateien: eigenes Zeichen, Leerzeichen oder Tab.
fn csv_bereich(ui: &mut egui::Ui, trenner: &mut CsvTrenner, eingabe: &mut Option<String>) -> Masse {
    bereich(ui, "CSV-Dateien", egui::Color32::from_rgb(90, 90, 90), |ui| {
        ui.label("Trennzeichen");
        ui.vertical(|ui| {
            let eigenes = match *trenner {
                CsvTrenner::Zeichen(_) => *trenner,
                _ => CsvTrenner::default(),
            };
            ui.horizontal(|ui| {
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
            });
            ui.radio_value(trenner, CsvTrenner::Leerzeichen, "Leerzeichen");
            ui.radio_value(trenner, CsvTrenner::Tab, "Tab");
        })
        .response
        .on_hover_text("Gilt für neu geschriebene CSV-Dateien. An vorhandene Dateien wird mit deren Trennzeichen angehängt. Beim Lesen wird das Trennzeichen erkannt.");
        ui.end_row();
    })
}

/// Vorgaben der GNSS-Messung: Koordinatenbezug, Einpassung, Kontrollen, Absteckung.
fn gnss_bereich(ui: &mut egui::Ui, g: &mut GnssParameter) -> Masse {
    bereich(ui, "GNSS – Einpassung und Absteckung", egui::Color32::from_rgb(20, 95, 80), |ui| {
        ui.label("Koordinatenbezug");
        auswahl(ui, |ui| egui::ComboBox::from_id_salt("gnss_bezug").width(AUSWAHL_BREITE).truncate().selected_text(g.bezug.anzeige()).show_ui(ui, |ui| {
            for b in GnssBezug::ALLE {
                ui.selectable_value(&mut g.bezug, b, b.anzeige());
            }
        }));
        ui.end_row();
        ui.label("Einpassung Lage");
        auswahl(ui, |ui| egui::ComboBox::from_id_salt("gnss_methode").width(AUSWAHL_BREITE).truncate().selected_text(g.methode.anzeige()).show_ui(ui, |ui| {
            for m in EinpassMethode::ALLE {
                ui.selectable_value(&mut g.methode, m, m.anzeige());
            }
        }));
        ui.end_row();
        ui.label("Einpassung Höhe");
        auswahl(ui, |ui| egui::ComboBox::from_id_salt("gnss_hoehe").width(AUSWAHL_BREITE).truncate().selected_text(g.hoehe.anzeige()).show_ui(ui, |ui| {
            for h in HoehenEinpassung::ALLE {
                ui.selectable_value(&mut g.hoehe, h, h.anzeige());
            }
        }));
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
    })
}

/// Vorgaben der Zielverfolgung.
fn robotik_bereich(ui: &mut egui::Ui, r: &mut RobotikParameter) -> Masse {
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
        ui.label("A-Taste (€) löst aus");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut r.a_taste_fast, false, "Messen");
            ui.selectable_value(&mut r.a_taste_fast, true, "Fast")
                .on_hover_text("Fast: die am Gerät anliegenden Messdaten speichern, ohne eine neue Messung auszulösen");
        });
        ui.end_row();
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
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bereiche_werden_in_reihenfolge_gleichmaessig_verteilt() {
        let hoehen = [100.0, 100.0, 100.0, 100.0, 300.0, 100.0];
        let g = verteile(&hoehen, 3);

        // Reihenfolge bleibt erhalten, jede Spalte ist belegt, die höchste Spalte ist so niedrig wie möglich
        assert_eq!(g.concat(), (0..hoehen.len()).collect::<Vec<_>>());
        assert!(g.iter().all(|s| !s.is_empty()));
        let hoechste = g.iter().map(|s| s.iter().map(|&i| hoehen[i]).sum::<f32>()).fold(0.0, f32::max);
        assert!((hoechste - 400.0).abs() < 1e-3, "{g:?}");
        assert_eq!(verteile(&hoehen, 1), vec![(0..6).collect::<Vec<_>>()]);
    }
}
